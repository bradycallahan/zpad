//! `zpad-session`: Crash-safe scratchpad persistence, portable mode resolution,
//! and atomic session snapshots for Zpad.

pub mod ipc;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use thiserror::Error;
use zpad_core::{Document, LineEnding, TextEncoding};

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Failed to persist atomic temp file: {0}")]
    Persist(#[from] tempfile::PersistError),
}

/// UI theme mode persisted across restarts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    SlateDark,
    PaperLight,
}

/// Lightweight metadata entry stored in `session.json` for each open tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionTabEntry {
    pub id: String,
    pub title: String,
    pub path: Option<PathBuf>,
    pub encoding: TextEncoding,
    pub line_ending: LineEnding,
    pub dirty: bool,
    pub cursor_byte: usize,
    /// Relative filename under `tabs/` holding persisted scratch/unsaved text when `dirty` or untitled.
    pub scratch_file: Option<String>,
}

/// Maximum number of recent file paths retained in `config.json`.
pub const MAX_RECENT_FILES: usize = 15;

/// User preferences and MRU recent-file history persisted to `config.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub font_size: f32,
    pub font_family: String,
    pub tab_width: usize,
    pub auto_indent: bool,
    pub auto_close_brackets: bool,
    pub word_wrap: bool,
    pub show_whitespace: bool,
    pub show_eol: bool,
    pub show_indent_guides: bool,
    pub show_doc_map: bool,
    pub show_function_list: bool,
    pub default_line_ending: LineEnding,
    pub window_width: f32,
    pub window_height: f32,
    pub recent_files: Vec<PathBuf>,
    pub custom_shortcuts: BTreeMap<String, String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            font_size: 14.0,
            font_family: "Cascadia Mono".to_owned(),
            tab_width: 4,
            auto_indent: true,
            auto_close_brackets: true,
            word_wrap: false,
            show_whitespace: false,
            show_eol: false,
            show_indent_guides: true,
            show_doc_map: false,
            show_function_list: false,
            #[cfg(windows)]
            default_line_ending: LineEnding::Crlf,
            #[cfg(not(windows))]
            default_line_ending: LineEnding::Lf,
            window_width: 1180.0,
            window_height: 770.0,
            recent_files: Vec::new(),
            custom_shortcuts: BTreeMap::new(),
        }
    }
}

impl AppConfig {
    /// Record `path` at the front of `recent_files` in MRU order, deduplicating & capping length.
    pub fn record_recent_file(&mut self, path: &Path) {
        self.recent_files.retain(|p| p != path);
        self.recent_files.insert(0, path.to_path_buf());
        if self.recent_files.len() > MAX_RECENT_FILES {
            self.recent_files.truncate(MAX_RECENT_FILES);
        }
    }

    pub fn clear_recent_files(&mut self) {
        self.recent_files.clear();
    }
}

/// Top-level workspace manifest persisted atomically to `session.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SessionManifest {
    pub version: u32,
    pub active_tab: usize,
    pub next_untitled_num: usize,
    pub theme: ThemeMode,
    #[serde(default)]
    pub theme_id: Option<String>,
    pub tabs: Vec<SessionTabEntry>,
}

/// Manages session persistence on disk using atomic temp-file swaps (`NamedTempFile::persist`).
#[derive(Debug, Clone)]
pub struct SessionStore {
    root: PathBuf,
}

impl SessionStore {
    /// Open or create a session store at `root`.
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, SessionError> {
        let root = root.into();
        fs::create_dir_all(root.join("tabs"))?;
        Ok(Self { root })
    }

    /// Resolve the default Zpad session directory.
    ///
    /// Supports portable mode: if `zpad.portable` or `portable.txt` sits next to the
    /// current executable, store session state under `./data/session/` beside the binary.
    pub fn default_root() -> PathBuf {
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
            && (dir.join("zpad.portable").exists() || dir.join("portable.txt").exists())
        {
            return dir.join("data").join("session");
        }

        #[cfg(windows)]
        {
            if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
                return PathBuf::from(local_app_data).join("Zpad").join("session");
            }
        }

        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            return PathBuf::from(xdg).join("zpad").join("session");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("zpad")
                .join("session");
        }

        std::env::temp_dir().join("zpad-session")
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Directory searched for user-defined JSON theme files (`themes/*.json`).
    pub fn themes_dir(&self) -> PathBuf {
        self.root.parent().unwrap_or(&self.root).join("themes")
    }

    /// Path to persistent user configuration (`config.json`).
    pub fn config_path(&self) -> PathBuf {
        self.root.parent().unwrap_or(&self.root).join("config.json")
    }

    /// Load `config.json`, falling back cleanly to defaults if absent or malformed.
    pub fn load_config(&self) -> AppConfig {
        let path = self.config_path();
        fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<AppConfig>(&bytes).ok())
            .unwrap_or_default()
    }

    /// Atomically persist `AppConfig` to `config.json`.
    pub fn save_config(&self, cfg: &AppConfig) -> Result<(), SessionError> {
        let path = self.config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_vec_pretty(cfg)?;
        write_atomic(&path, &json)?;
        Ok(())
    }

    /// Persist a single tab's scratch text atomically under `tabs/<id>.txt`.
    pub fn save_tab_scratch(&self, id: &str, text_lf: &str) -> Result<String, SessionError> {
        let tabs_dir = self.root.join("tabs");
        fs::create_dir_all(&tabs_dir)?;
        let safe_name = format!("{}.txt", sanitize_id(id));
        let dest = tabs_dir.join(&safe_name);
        write_atomic(&dest, text_lf.as_bytes())?;
        Ok(safe_name)
    }

    /// Remove a tab's scratch backing file when closed or cleanly saved to disk.
    pub fn remove_tab_scratch(&self, scratch_file: &str) {
        let path = self.root.join("tabs").join(scratch_file);
        let _ = fs::remove_file(path);
    }

    /// Persist the full workspace manifest and scratch buffers for untitled/dirty tabs.
    pub fn save_workspace(
        &self,
        docs: &[Document],
        active_tab: usize,
        next_untitled_num: usize,
        theme: ThemeMode,
    ) -> Result<(), SessionError> {
        self.save_workspace_with_theme(docs, active_tab, next_untitled_num, theme, None)
    }

    /// Persist the full workspace manifest including an explicit extensible `theme_id`.
    pub fn save_workspace_with_theme(
        &self,
        docs: &[Document],
        active_tab: usize,
        next_untitled_num: usize,
        theme: ThemeMode,
        theme_id: Option<&str>,
    ) -> Result<(), SessionError> {
        let mut entries = Vec::with_capacity(docs.len());
        let mut live_files = Vec::new();

        for doc in docs {
            let needs_scratch = doc.path().is_none() || doc.is_dirty();
            let scratch_file = if needs_scratch {
                let fname = self.save_tab_scratch(doc.id(), &doc.text())?;
                live_files.push(fname.clone());
                Some(fname)
            } else {
                None
            };

            entries.push(SessionTabEntry {
                id: doc.id().to_owned(),
                title: doc.title().to_owned(),
                path: doc.path().map(Path::to_path_buf),
                encoding: doc.encoding(),
                line_ending: doc.line_ending(),
                dirty: doc.is_dirty(),
                cursor_byte: doc.cursor_byte(),
                scratch_file,
            });
        }

        // Prune orphaned scratch files left by closed tabs
        if let Ok(rd) = fs::read_dir(self.root.join("tabs")) {
            for item in rd.flatten() {
                let name = item.file_name().to_string_lossy().into_owned();
                if !live_files.contains(&name) {
                    let _ = fs::remove_file(item.path());
                }
            }
        }

        let manifest = SessionManifest {
            version: 1,
            active_tab: active_tab.min(entries.len().saturating_sub(1)),
            next_untitled_num,
            theme,
            theme_id: theme_id.map(str::to_owned),
            tabs: entries,
        };
        let json = serde_json::to_vec_pretty(&manifest)?;
        write_atomic(&self.root.join("session.json"), &json)?;
        Ok(())
    }

    /// Restore the workspace manifest and rebuild `Document` instances.
    pub fn load_workspace(&self) -> Result<Option<(SessionManifest, Vec<Document>)>, SessionError> {
        let manifest_path = self.root.join("session.json");
        if !manifest_path.exists() {
            return Ok(None);
        }
        let raw = fs::read(&manifest_path)?;
        let manifest: SessionManifest = serde_json::from_slice(&raw)?;
        let mut docs = Vec::with_capacity(manifest.tabs.len());

        for entry in &manifest.tabs {
            if let Some(ref scratch) = entry.scratch_file {
                let scratch_path = self.root.join("tabs").join(scratch);
                if let Ok(text_lf) = fs::read_to_string(&scratch_path) {
                    let mut doc = Document::from_text(
                        &entry.id,
                        &entry.title,
                        entry.path.clone(),
                        &text_lf,
                        entry.encoding,
                        entry.line_ending,
                    );
                    if entry.dirty {
                        // Force dirty marker when recovering unsaved modifications to disk-backed or scratch tabs
                        let restored = doc.text();
                        doc.replace_all_text("");
                        doc.replace_all_text(&restored);
                    }
                    doc.set_cursor_byte(entry.cursor_byte, false);
                    docs.push(doc);
                    continue;
                }
            }

            if let Some(ref path) = entry.path
                && let Ok(mut doc) = Document::load_from_path(&entry.id, path)
            {
                doc.set_cursor_byte(entry.cursor_byte, false);
                docs.push(doc);
            }
        }

        Ok(Some((manifest, docs)))
    }
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), SessionError> {
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.flush()?;
    tmp.persist(dest)?;
    Ok(())
}

fn sanitize_id(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn scratchpad_persists_and_restores_across_restarts() {
        let dir = tempdir().unwrap();
        let store = SessionStore::new(dir.path()).unwrap();

        let mut doc1 = Document::new_untitled("tab-1", "Untitled 1");
        doc1.insert_text("Scratchpad note line 1\nLine 2");
        doc1.set_cursor_byte(10, false);

        let mut doc2 = Document::new_untitled("tab-2", "Untitled 2");
        doc2.insert_text("SELECT * FROM logs;");

        store
            .save_workspace(&[doc1, doc2], 1, 3, ThemeMode::PaperLight)
            .unwrap();

        let (manifest, restored) = store.load_workspace().unwrap().expect("manifest exists");
        assert_eq!(manifest.active_tab, 1);
        assert_eq!(manifest.next_untitled_num, 3);
        assert_eq!(manifest.theme, ThemeMode::PaperLight);
        assert_eq!(restored.len(), 2);
        assert_eq!(restored[0].text(), "Scratchpad note line 1\nLine 2");
        assert_eq!(restored[0].cursor_byte(), 10);
        assert!(restored[0].is_dirty());
        assert_eq!(restored[1].text(), "SELECT * FROM logs;");
    }

    #[test]
    fn orphaned_scratch_files_are_pruned_on_save() {
        let dir = tempdir().unwrap();
        let store = SessionStore::new(dir.path()).unwrap();
        let orphan = store.save_tab_scratch("old-tab", "stale").unwrap();
        assert!(dir.path().join("tabs").join(&orphan).exists());

        let doc = Document::new_untitled("tab-1", "Untitled 1");
        store
            .save_workspace(&[doc], 0, 2, ThemeMode::SlateDark)
            .unwrap();
        assert!(!dir.path().join("tabs").join(&orphan).exists());
    }

    #[test]
    fn config_and_recent_files_persist_atomically() {
        let dir = tempdir().unwrap();
        let store = SessionStore::new(dir.path().join("session")).unwrap();
        let mut cfg = store.load_config();
        assert_eq!(cfg.tab_width, 4);
        assert!(cfg.auto_indent);

        for i in 0..20 {
            cfg.record_recent_file(&PathBuf::from(format!("D:\\work\\file-{i}.txt")));
        }
        cfg.record_recent_file(&PathBuf::from("D:\\work\\file-3.txt"));
        cfg.font_size = 16.0;
        cfg.tab_width = 2;
        store.save_config(&cfg).unwrap();

        let reloaded = store.load_config();
        assert_eq!(reloaded.font_size, 16.0);
        assert_eq!(reloaded.tab_width, 2);
        assert_eq!(reloaded.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(
            reloaded.recent_files[0],
            PathBuf::from("D:\\work\\file-3.txt")
        );
    }
}
