use super::*;
use crate::i18n::Language;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MAX_RECENT_PROJECTS: usize = 10;

fn default_use_proxies() -> bool {
    true
}

fn default_whisper_language() -> String {
    "auto".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPreferences {
    pub language: Language,
    pub default_preview_max_width: u32,
    pub autosave_interval_secs: u64,
    #[serde(default)]
    pub recent_projects: Vec<PathBuf>,
    #[serde(default = "default_use_proxies")]
    pub use_proxies: bool,
    #[serde(default)]
    pub auto_proxy_over_1080p: bool,
    #[serde(default)]
    pub whisper_cli_path: Option<PathBuf>,
    #[serde(default)]
    pub whisper_model_path: Option<PathBuf>,
    #[serde(default = "default_whisper_language")]
    pub whisper_language: String,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            language: Language::En,
            default_preview_max_width: 0,
            autosave_interval_secs: AUTOSAVE_INTERVAL_SECS,
            recent_projects: Vec::new(),
            use_proxies: true,
            auto_proxy_over_1080p: false,
            whisper_cli_path: None,
            whisper_model_path: None,
            whisper_language: default_whisper_language(),
        }
    }
}

pub fn default_prefs_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("yuicut_prefs.json")))
}

pub fn default_proxies_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("proxies")))
        .unwrap_or_else(|| PathBuf::from("proxies"))
}

pub fn default_media_cache_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("media_cache")))
        .unwrap_or_else(|| PathBuf::from("media_cache"))
}

impl AppPreferences {
    pub fn record_recent_project(&mut self, path: &Path) {
        #[cfg(windows)]
        let key = path.to_string_lossy().to_ascii_lowercase();
        self.recent_projects.retain(|existing| {
            #[cfg(windows)]
            {
                existing.to_string_lossy().to_ascii_lowercase() != key
            }
            #[cfg(not(windows))]
            {
                existing != path
            }
        });
        self.recent_projects.insert(0, path.to_path_buf());
        self.recent_projects.truncate(MAX_RECENT_PROJECTS);
    }

    pub fn clear_recent_projects(&mut self) {
        self.recent_projects.clear();
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str::<Self>(&raw).unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> bool {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    tracing::warn!("Could not create preferences directory: {e}");
                    return false;
                }
            }
        }
        let Ok(json) = serde_json::to_string_pretty(self) else {
            return false;
        };
        let tmp_path = path.with_extension("json.tmp");
        if std::fs::write(&tmp_path, json).is_err() {
            let _ = std::fs::remove_file(&tmp_path);
            return false;
        }
        if std::fs::rename(&tmp_path, path).is_err() {
            let _ = std::fs::remove_file(path);
            if std::fs::rename(&tmp_path, path).is_err() {
                let _ = std::fs::remove_file(&tmp_path);
                return false;
            }
        }
        true
    }
}

impl YuiCutApp {
    pub fn save_preferences(&self) -> bool {
        let Some(ref path) = self.prefs_path else {
            return false;
        };
        self.prefs.save_to(path)
    }

    pub fn record_recent_project(&mut self, path: &Path) {
        self.prefs.record_recent_project(path);
        self.save_preferences();
    }

    pub fn window_title(&self) -> String {
        if self.project_dirty {
            format!("{}* — YuiCut", self.project.name)
        } else {
            format!("{} — YuiCut", self.project.name)
        }
    }

    pub fn mark_dirty(&mut self) {
        self.project_dirty = true;
        self.autosave_dirty = true;
    }

    pub fn mark_clean(&mut self) {
        self.project_dirty = false;
        self.autosave_dirty = false;
        self.last_autosave_at = Instant::now();
    }

    pub fn write_autosave_now(&mut self) -> bool {
        let Some(ref path) = self.autosave_path else {
            return false;
        };
        if let Some(parent) = path.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                tracing::warn!("Could not create autosave directory: {e}");
                return false;
            }
        }
        let tmp_path = path.with_extension("json.tmp");
        match save_project(&self.project, &tmp_path) {
            Ok(()) => {
                if let Err(e) = std::fs::rename(&tmp_path, path) {
                    let _ = std::fs::remove_file(path);
                    if let Err(e2) = std::fs::rename(&tmp_path, path) {
                        let _ = std::fs::remove_file(&tmp_path);
                        tracing::warn!("Could not move autosave file ({e} / {e2})");
                        return false;
                    }
                }
                self.autosave_dirty = false;
                self.last_autosave_at = Instant::now();
                true
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp_path);
                tracing::warn!("Could not write autosave file: {e}");
                false
            }
        }
    }

    pub fn remove_autosave_file(&mut self) {
        if let Some(ref path) = self.autosave_path {
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            let tmp_path = path.with_extension("json.tmp");
            if tmp_path.exists() {
                let _ = std::fs::remove_file(&tmp_path);
            }
        }
        self.autosave_dirty = false;
        self.pending_autosave_recovery = false;
    }

    pub fn tick_autosave(&mut self) {
        let interval = self.prefs.autosave_interval_secs;
        if interval == 0
            || self.pending_autosave_recovery
            || !self.autosave_dirty
            || self.autosave_path.is_none()
        {
            return;
        }
        if self.last_autosave_at.elapsed() >= Duration::from_secs(interval) {
            self.write_autosave_now();
        }
    }

    pub fn restore_autosave(&mut self) {
        let Some(path) = self.autosave_path.clone() else {
            self.pending_autosave_recovery = false;
            return;
        };
        match load_project(&path) {
            Ok(proj) => {
                self.pending_autosave_recovery = false;
                self.load_project_into_state(proj, None);
                self.mark_dirty();
                tracing::info!("Project restored from autosave: {}", path.display());
            }
            Err(e) => {
                tracing::warn!("Could not restore autosave: {e}");
                self.pending_autosave_recovery = false;
            }
        }
    }

    pub fn discard_autosave(&mut self) {
        self.remove_autosave_file();
    }

    pub fn reset_to_new_project(&mut self) {
        self.project_gen = self.project_gen.wrapping_add(1);
        self.cancel_whisper_subtitles();
        self.stop_playback();
        self.history = HistoryStack::new(100);
        let untitled = self.t().untitled_project;
        self.project = Project::new_default(untitled);
        self.project_path = None;
        self.clear_clip_selection();
        self.clipboard_clips.clear();
        self.context_clip_id = None;
        self.context_marker_id = None;
        self.context_empty_gap = None;
        self.context_keyframe = None;
        self.pending_drop_batches.clear();
        self.inspector_edit_session = None;
        self.playhead_us = 0;
        self.frame_cache.clear();
        self.retire_all_media_textures();
        self.missing_asset_ids.clear();
        self.proxy_paths.clear();
        self.proxy_generating.clear();
        self.selected_media_ids.clear();
        self.media_last_selected_id = None;
        self.media_marquee = None;
        self.pending_imports = 0;
        self.drag = TimelineDrag::None;
        self.snap_guide_us = None;
        self.dragging_asset_id = None;
        self.preview_text_drag = None;
        self.preview_clip_drag = None;
        self.editing_preview_text = None;
        if !self.is_export_running() {
            self.export_modal.open = false;
            self.export_modal.video_title = untitled.into();
            self.export_modal.output_dir.clear();
            self.export_modal.active_export_path = None;
            self.export_modal.width = self.project.width;
            self.export_modal.height = self.project.height;
            self.export_modal.fps = self.project.fps;
            self.export_modal.scope = ExportScope::FullTimeline;
            self.export_modal.state = ExportState::Idle;
        }
        self.mark_clean();
        self.remove_autosave_file();
    }

    pub fn load_project_into_state(&mut self, mut proj: Project, path: Option<PathBuf>) {
        self.project_gen = self.project_gen.wrapping_add(1);
        self.cancel_whisper_subtitles();
        for asset in &mut proj.assets {
            if asset.modified_at_secs.is_none() && asset.path.exists() {
                asset.modified_at_secs = std::fs::metadata(&asset.path)
                    .ok()
                    .and_then(|m| m.modified().ok().or_else(|| m.created().ok()))
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs());
            }
        }
        self.stop_playback();
        self.frame_cache.clear();
        self.retire_all_media_textures();
        self.history = HistoryStack::new(100);
        self.selected_media_ids.clear();
        self.media_last_selected_id = None;
        self.media_marquee = None;
        self.pending_imports = 0;
        self.inspector_edit_session = None;
        self.clipboard_clips.clear();
        self.project = proj;
        self.proxy_generating.clear();
        self.refresh_existing_proxies();
        self.refresh_missing_assets();
        let thumb_assets: Vec<MediaAsset> = self
            .project
            .assets
            .iter()
            .filter(|a| !self.missing_asset_ids.contains(&a.id))
            .cloned()
            .collect();
        for asset in thumb_assets {
            self.queue_thumbnail(asset);
        }
        self.ensure_timeline_assets_analyzed();
        self.project_path = path;
        self.clear_clip_selection();
        self.context_clip_id = None;
        self.context_marker_id = None;
        self.context_empty_gap = None;
        self.context_keyframe = None;
        self.pending_drop_batches.clear();
        self.drag = TimelineDrag::None;
        self.snap_guide_us = None;
        self.dragging_asset_id = None;
        self.preview_text_drag = None;
        self.preview_clip_drag = None;
        self.editing_preview_text = None;
        self.playhead_us = 0;
        if !self.is_export_running() {
            self.export_modal.open = false;
            self.export_modal.video_title = self.project.name.clone();
            self.export_modal.output_dir.clear();
            self.export_modal.active_export_path = None;
            self.export_modal.width = self.project.width;
            self.export_modal.height = self.project.height;
            self.export_modal.fps = self.project.fps;
            self.export_modal.scope = ExportScope::FullTimeline;
            self.export_modal.state = ExportState::Idle;
        }
        self.mark_clean();
        self.remove_autosave_file();
    }
}
