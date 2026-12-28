mod editing;
mod export;
mod media;
mod persistence;
mod playback;

use crossbeam_channel::{Receiver, Sender};
use egui::{Context, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use uuid::Uuid;
use yuicut_core::*;
use yuicut_media::{
    detected_cpu_threads, extract_audio_waveform, filmstrip_timestamps, AudioPlayer,
    DetectedGpuCodec, ExportCancelHandle, ExportCodec, ExportFormat, ExportProgress,
    FfmpegCliBackend, MediaBackend, RgbaFrame, VideoPlaybackStream, EXPORT_CANCELLED_ERR,
};
use yuicut_render::{
    rgba_frame_to_color_image, rgba_frame_to_color_image_opaque, FrameCache, FrameKey,
    PreviewTexture,
};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftTab {
    Media,
    Titles,
    Inspector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaDateSort {
    None,
    DateDesc,
    DateAsc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaTypeFilter {
    All,
    Video,
    Audio,
    Image,
}

#[derive(Debug, Clone)]
pub struct DecodeRequest {
    pub key: FrameKey,
    pub clip_id: Uuid,
    pub asset: MediaAsset,
    pub time_us: TimeUs,
    pub gen: u64,
}

#[derive(Clone)]
pub struct DecodeResult {
    pub key: FrameKey,
    pub gen: u64,
    pub image: Option<Arc<egui::ColorImage>>,
}

#[derive(Debug, Clone)]
pub enum ImportJob {
    ProbeAndThumb {
        path: PathBuf,
        project_gen: u64,
    },
    ThumbOnly {
        asset: MediaAsset,
        project_gen: u64,
    },
}

#[derive(Debug, Clone)]
pub enum ImportEvent {
    AssetProbed {
        asset: MediaAsset,
        project_gen: u64,
    },
    ThumbnailReady {
        asset_id: Uuid,
        frame: RgbaFrame,
        project_gen: u64,
    },
    Failed {
        path: PathBuf,
        project_gen: u64,
    },
}

#[derive(Debug, Clone)]
pub struct PendingTimelineDropBatch {
    pub project_gen: u64,
    pub target_track_idx: usize,
    pub start_time_us: TimeUs,
    pub slots: Vec<(PathBuf, Option<Option<Uuid>>)>,
}

pub struct ProxyJob {
    pub asset_id: Uuid,
    pub src_path: PathBuf,
    pub dst_path: PathBuf,
    pub proxy_cache_gen: u64,
    pub project_gen: u64,
}

pub enum ProxyEvent {
    Ready {
        asset_id: Uuid,
        proxy_path: PathBuf,
        width: u32,
        height: u32,
        proxy_cache_gen: u64,
        project_gen: u64,
    },
    Failed {
        asset_id: Uuid,
        error: String,
        proxy_cache_gen: u64,
        project_gen: u64,
    },
}

#[derive(Debug, Clone)]
pub struct MediaMarqueeState {
    /// Anchor point in ScrollArea content coordinates (relative to scrolled content top-left).
    pub start_content: egui::Pos2,
    /// Selection that existed before starting the marquee (preserved when Ctrl/Shift is held).
    pub base_selection: Vec<Uuid>,
}

#[derive(Debug, Clone)]
pub enum AssetAnalysisEvent {
    Waveform {
        asset_id: Uuid,
        peaks: Vec<f32>,
    },
    FilmstripFrame {
        asset_id: Uuid,
        time_us: TimeUs,
        frame: RgbaFrame,
    },
}

#[derive(Debug, Clone)]
pub enum WhisperEvent {
    Finished {
        clip_start_us: TimeUs,
        clip_dur_us: TimeUs,
        speed: f32,
        project_gen: u64,
        srt: String,
    },
    Failed {
        project_gen: u64,
        message: String,
    },
    Cancelled {
        project_gen: u64,
    },
}

#[derive(Debug, Clone)]
pub enum ExportState {
    Idle,
    Running {
        progress: ExportProgress,
    },
    Done {
        output_path: PathBuf,
        file_size_bytes: Option<u64>,
    },
    Cancelled,
    GpuUnavailableAskCpu {
        reason: String,
    },
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportScope {
    FullTimeline,
    InOutRange,
    SelectedClip { clip_id: Uuid, isolated: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpModalTab {
    Shortcuts,
    About,
}

#[derive(Debug, Clone)]
pub struct ExportModalState {
    pub open: bool,
    pub video_title: String,
    pub output_dir: String,
    pub active_export_path: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: ExportCodec,
    pub format: ExportFormat,
    pub user_selected_cpu: bool,
    pub crf: u8,
    pub discord_compress_20mb: bool,
    pub scope: ExportScope,
    pub state: ExportState,
}

impl ExportModalState {
    pub fn resolved_output_path(&self) -> Option<PathBuf> {
        let dir = self.output_dir.trim();
        let title = self.video_title.trim();
        if dir.is_empty() || title.is_empty() {
            return None;
        }
        let sanitized: String = title
            .chars()
            .map(|c| match c {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
                _ => c,
            })
            .collect();
        let clean = sanitized.trim().trim_end_matches('.');
        if clean.is_empty() {
            return None;
        }
        let mut stem = clean;
        for ext in [".mp4", ".mp3", ".wav"] {
            if let Some(pos) = clean.len().checked_sub(ext.len()) {
                if clean.is_char_boundary(pos) && clean[pos..].eq_ignore_ascii_case(ext) {
                    stem = &clean[..pos];
                    break;
                }
            }
        }
        let stem = stem.trim().trim_end_matches('.');
        if stem.is_empty() {
            return None;
        }
        let file_name = format!("{stem}.{}", self.format.extension());
        Some(PathBuf::from(dir).join(file_name))
    }
}

#[derive(Debug, Clone)]
pub enum TimelineDrag {
    None,
    ScrubbingPlayhead {
        was_playing: bool,
    },
    ScrubbingFromSplitPill {
        was_playing: bool,
        press_x: f32,
        press_y: f32,
        grab_offset_y: f32,
        dragged: bool,
        scrubbed_x: bool,
    },
    MoveClip {
        clip_id: Uuid,
        offset_us: TimeUs,
        press_x: f32,
        started: bool,
        snapshot_pushed: bool,
        group_origins: Vec<(Uuid, TimeUs)>,
    },
    TrimLeft {
        clip_id: Uuid,
        snapshot_pushed: bool,
    },
    TrimRight {
        clip_id: Uuid,
        snapshot_pushed: bool,
    },
    AdjustVolume {
        clip_id: Uuid,
        press_y: f32,
        started: bool,
        snapshot_pushed: bool,
    },
    AdjustFadeIn {
        clip_id: Uuid,
        start_x: f32,
        start_fade_us: TimeUs,
        snapshot_pushed: bool,
    },
    AdjustFadeOut {
        clip_id: Uuid,
        start_x: f32,
        start_fade_us: TimeUs,
        snapshot_pushed: bool,
    },
    MoveKeyframe {
        clip_id: Uuid,
        orig_time_us: TimeUs,
        current_time_us: TimeUs,
        orig_keyframes: ClipKeyframes,
        snapshot_pushed: bool,
    },
    ResizeTrack {
        track_idx: usize,
        start_y: f32,
        start_height: f32,
    },
    ReorderTrack {
        track_idx: usize,
        press_y: f32,
        started: bool,
        insert_slot: usize,
    },
    MarqueeSelect {
        anchor: egui::Pos2,
        current: egui::Pos2,
        additive: bool,
        initial_selection: Vec<Uuid>,
        was_playing: bool,
        dragged: bool,
    },
}

#[derive(Debug, Clone)]
pub struct PreviewTextDrag {
    pub clip_id: Uuid,
    pub grab_offset: egui::Vec2,
    pub snapshot_pushed: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum PreviewClipDragMode {
    Move { start_pos_x: f32, start_pos_y: f32 },
    Scale { start_dist: f32, start_scale: f32 },
    Rotate { start_angle: f32, start_rotation_deg: f32 },
}

#[derive(Debug, Clone)]
pub struct PreviewClipDrag {
    pub clip_id: Uuid,
    pub start_mouse: egui::Pos2,
    pub mode: PreviewClipDragMode,
    pub snapshot_pushed: bool,
}

#[derive(Debug, Clone)]
pub struct SystemFontEntry {
    pub display_name: String,
    pub path: PathBuf,
}

fn friendly_font_name(path: &std::path::Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Font")
        .to_lowercase();
    let known = match stem.as_str() {
        "arial" => Some("Arial"),
        "arialbd" => Some("Arial Bold"),
        "ariali" => Some("Arial Italic"),
        "arialbi" => Some("Arial Bold Italic"),
        "ariblk" => Some("Arial Black"),
        "calibri" => Some("Calibri"),
        "calibrib" => Some("Calibri Bold"),
        "comic" => Some("Comic Sans MS"),
        "comicbd" => Some("Comic Sans MS Bold"),
        "consola" => Some("Consolas"),
        "cour" => Some("Courier New"),
        "georgia" => Some("Georgia"),
        "impact" => Some("Impact"),
        "segoeuib" => Some("Segoe UI Bold"),
        "segoeui" => Some("Segoe UI"),
        "tahoma" => Some("Tahoma"),
        "tahomabd" => Some("Tahoma Bold"),
        "times" => Some("Times New Roman"),
        "trebuc" => Some("Trebuchet MS"),
        "verdana" => Some("Verdana"),
        "verdanab" => Some("Verdana Bold"),
        "dejavusans" => Some("DejaVu Sans"),
        "dejavusans-bold" => Some("DejaVu Sans Bold"),
        "dejavuserif" => Some("DejaVu Serif"),
        "liberationsans-regular" => Some("Liberation Sans"),
        "notosans-regular" => Some("Noto Sans"),
        _ => None,
    };
    if let Some(name) = known {
        return name.to_string();
    }
    let raw = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Font")
        .replace(['_', '-'], " ");
    raw
}

fn scan_font_dir(dir: &std::path::Path, depth: usize, out: &mut Vec<SystemFontEntry>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 1 {
                scan_font_dir(&path, depth - 1, out);
            }
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase());
        if matches!(ext.as_deref(), Some("ttf") | Some("otf")) {
            out.push(SystemFontEntry {
                display_name: friendly_font_name(&path),
                path,
            });
        }
    }
}

pub fn scan_system_fonts() -> Vec<SystemFontEntry> {
    let mut fonts = Vec::new();
    #[cfg(windows)]
    {
        scan_font_dir(std::path::Path::new(r"C:\Windows\Fonts"), 1, &mut fonts);
    }
    #[cfg(not(windows))]
    {
        scan_font_dir(std::path::Path::new("/usr/share/fonts"), 3, &mut fonts);
        scan_font_dir(std::path::Path::new("/usr/local/share/fonts"), 3, &mut fonts);
    }
    fonts.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
    });
    fonts.dedup_by(|a, b| a.display_name.eq_ignore_ascii_case(&b.display_name));
    fonts
}

#[derive(Debug, Clone)]
pub struct PreviewTextEdit {
    pub clip_id: Uuid,
    pub snapshot_pushed: bool,
    pub request_focus: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InspectorEditSession {
    pub clip_id: Uuid,
    pub field_key: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingConfirmAction {
    NewProject,
    OpenProject,
    OpenRecent(PathBuf),
    ExitApp,
}

pub const AUTOSAVE_INTERVAL_SECS: u64 = 60;

pub fn default_autosave_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("autosave").join("yuicut_autosave.json")))
}

struct StartupProbeResult {
    backend: FfmpegCliBackend,
    ffmpeg_ready: bool,
    available_fonts: Option<Vec<SystemFontEntry>>,
}

pub struct YuiCutApp {
    pub project: Project,
    pub project_path: Option<PathBuf>,
    pub history: HistoryStack,
    pub project_dirty: bool,
    pub autosave_dirty: bool,
    pub autosave_path: Option<PathBuf>,
    pub last_autosave_at: Instant,
    pub pending_autosave_recovery: bool,
    pub pending_confirm: Option<PendingConfirmAction>,
    pub allow_close_now: bool,
    pub last_window_title: String,
    pub inspector_edit_session: Option<InspectorEditSession>,
    pub missing_asset_ids: HashSet<Uuid>,
    pub selected_clip_id: Option<Uuid>,
    pub selected_clip_ids: Vec<Uuid>,
    pub clipboard_clips: Vec<(usize, Clip)>,
    pub clipboard_attributes: Option<ClipAttributes>,
    pub context_clip_id: Option<Uuid>,
    pub context_marker_id: Option<Uuid>,
    pub context_empty_gap: Option<(usize, TimeUs)>,
    pub context_keyframe: Option<(Uuid, TimeUs)>,
    pub timeline_tracks_rect: Option<egui::Rect>,
    pub timeline_base_y: f32,
    pub pending_drop_batches: Vec<PendingTimelineDropBatch>,
    pub left_tab: LeftTab,

    // Playback & timeline viewport
    pub playhead_us: TimeUs,
    pub is_playing: bool,
    pub playback_anchor: Option<(Instant, TimeUs)>,
    pub zoom_px_per_sec: f32,
    pub timeline_viewport_width: f32,
    pub scroll_x_px: f32,
    pub scroll_y_px: f32,
    pub vu_level_l: f32,
    pub vu_level_r: f32,
    pub vu_last_tick: Instant,
    pub snap_enabled: bool,
    pub auto_close_gaps: bool,
    pub auto_crossfade: bool,
    pub snap_guide_us: Option<TimeUs>,
    pub preview_max_width: u32,
    pub preview_volume: f32,
    pub preview_muted: bool,
    pub drag: TimelineDrag,
    pub split_pill_y_offset: f32,
    pub dragging_asset_id: Option<Uuid>,
    pub preview_text_drag: Option<PreviewTextDrag>,
    pub preview_clip_drag: Option<PreviewClipDrag>,
    pub editing_preview_text: Option<PreviewTextEdit>,
    pub available_fonts: Vec<SystemFontEntry>,
    loaded_font_families: HashMap<String, egui::FontFamily>,
    font_defs: egui::FontDefinitions,

    // Media backend & async decode
    pub backend: Arc<FfmpegCliBackend>,
    pub shared_backend: Arc<std::sync::RwLock<Arc<FfmpegCliBackend>>>,
    pub ffmpeg_ready: bool,
    pub startup_probing: bool,
    startup_probe_rx: Option<Receiver<StartupProbeResult>>,
    pub available_gpu_codecs: Vec<DetectedGpuCodec>,
    pub cpu_threads: usize,
    decode_tx: Sender<DecodeRequest>,
    decode_rx: Receiver<DecodeResult>,
    pub decode_gen: Arc<AtomicU64>,
    pub live_playhead_us: Arc<AtomicI64>,
    pending_keys: HashSet<FrameKey>,
    import_job_tx: Sender<ImportJob>,
    import_res_rx: Receiver<ImportEvent>,
    pub pending_imports: usize,
    asset_job_tx: Sender<MediaAsset>,
    asset_meta_rx: Receiver<AssetAnalysisEvent>,
    analyzed_asset_ids: HashSet<Uuid>,
    pub proxies_dir: PathBuf,
    pub proxy_paths: HashMap<Uuid, (PathBuf, u32, u32)>,
    pub proxy_generating: HashSet<Uuid>,
    pub proxy_cache_gen: u64,
    pub project_gen: u64,
    pub proxy_job_tx: Sender<ProxyJob>,
    pub proxy_res_rx: Receiver<ProxyEvent>,
    pub frame_cache: FrameCache,
    pub preview_textures: HashMap<Uuid, PreviewTexture>,
    pub thumb_textures: HashMap<Uuid, TextureHandle>,
    pub filmstrip_textures: HashMap<Uuid, Vec<(TimeUs, TextureHandle)>>,
    pub audio_waveforms: HashMap<Uuid, Vec<f32>>,
    pub retired_textures: Vec<(u8, TextureHandle)>,
    pub audio_player: AudioPlayer,
    pub video_streams: HashMap<Uuid, VideoPlaybackStream>,
    egui_ctx: Context,

    // Media Bin filter, selection & sort state
    pub media_filter_open: bool,
    pub media_date_sort: MediaDateSort,
    pub media_type_filter: MediaTypeFilter,
    pub media_search_query: String,
    pub selected_media_ids: Vec<Uuid>,
    pub media_last_selected_id: Option<Uuid>,
    pub media_marquee: Option<MediaMarqueeState>,

    // Startup window state
    pub startup_maximize_frames: u8,

    // Preferences & i18n
    pub prefs: persistence::AppPreferences,
    pub prefs_path: Option<PathBuf>,
    pub preferences_modal_open: bool,

    // Help & About modal
    pub help_modal_open: bool,
    pub help_modal_tab: HelpModalTab,

    // Export modal
    pub export_modal: ExportModalState,
    export_rx: Option<Receiver<Result<ExportProgress, String>>>,
    export_cancel: Option<ExportCancelHandle>,

    // Offline Auto-Subtitles (Whisper CLI)
    pub whisper_rx: Option<Receiver<WhisperEvent>>,
    pub whisper_cancel: Option<ExportCancelHandle>,
    pub whisper_status: Option<String>,
    pub whisper_running: bool,
}

impl YuiCutApp {
    pub fn t(&self) -> &'static crate::i18n::Strings {
        crate::i18n::strings(self.prefs.language)
    }

    pub fn codec_display_label(&self, codec: ExportCodec) -> String {
        if let Some(found) = self.available_gpu_codecs.iter().find(|g| g.codec == codec) {
            return found.display_label.clone();
        }
        codec.display_name().to_string()
    }

    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let prefs_path = persistence::default_prefs_path();
        let prefs = prefs_path
            .as_deref()
            .map(persistence::AppPreferences::load_from)
            .unwrap_or_default();
        let mut app = Self::new_with_ctx(
            cc.egui_ctx.clone(),
            default_autosave_path(),
            prefs,
            prefs_path,
            true,
        );
        if app.autosave_path.as_ref().is_some_and(|p| p.exists()) {
            app.pending_autosave_recovery = true;
        }
        app
    }

    #[cfg(test)]
    pub fn new_for_test(ctx: Context) -> Self {
        Self::new_with_ctx(ctx, None, persistence::AppPreferences::default(), None, false)
    }

    fn new_with_ctx(
        egui_ctx: Context,
        autosave_path: Option<PathBuf>,
        prefs: persistence::AppPreferences,
        prefs_path: Option<PathBuf>,
        scan_fonts: bool,
    ) -> Self {
        let backend = Arc::new(FfmpegCliBackend::discover_fast());
        let shared_backend = Arc::new(std::sync::RwLock::new(Arc::clone(&backend)));
        let ffmpeg_ready = true;
        let available_gpu_codecs: Vec<DetectedGpuCodec> = Vec::new();
        let cpu_threads = detected_cpu_threads();
        let available_fonts = Vec::new();

        let (startup_tx, startup_rx) = crossbeam_channel::bounded::<StartupProbeResult>(1);
        {
            let probe_base = (*backend).clone();
            let probe_ctx = egui_ctx.clone();
            let _ = thread::Builder::new()
                .name("yuicut-startup-probe".into())
                .spawn(move || {
                    let avail_base = probe_base.clone();
                    let gpu_base = probe_base.clone();
                    let (ffmpeg_ready, probed_backend, available_fonts) = thread::scope(|s| {
                        let avail_handle = s.spawn(move || avail_base.is_available());
                        let gpu_handle = s.spawn(move || gpu_base.with_detected_gpu_codecs());
                        let fonts_handle = s.spawn(move || {
                            if scan_fonts {
                                Some(scan_system_fonts())
                            } else {
                                None
                            }
                        });
                        let ffmpeg_ready = avail_handle.join().unwrap_or(false);
                        let probed_backend = gpu_handle.join().unwrap_or(probe_base);
                        let available_fonts = fonts_handle.join().unwrap_or(None);
                        (ffmpeg_ready, probed_backend, available_fonts)
                    });
                    let _ = startup_tx.send(StartupProbeResult {
                        backend: probed_backend,
                        ffmpeg_ready,
                        available_fonts,
                    });
                    probe_ctx.request_repaint();
                });
        }

        let (req_tx, req_rx) = crossbeam_channel::unbounded::<DecodeRequest>();
        let (res_tx, res_rx) = crossbeam_channel::unbounded::<DecodeResult>();
        let decode_gen = Arc::new(AtomicU64::new(0));
        let live_playhead_us = Arc::new(AtomicI64::new(0));

        for idx in 0..2 {
            let worker_rx = req_rx.clone();
            let worker_tx = res_tx.clone();
            let worker_shared = Arc::clone(&shared_backend);
            let worker_ctx = egui_ctx.clone();
            let worker_gen = Arc::clone(&decode_gen);
            let _ = thread::Builder::new()
                .name(format!("yuicut-decode-worker-{idx}"))
                .spawn(move || {
                    while let Ok(first) = worker_rx.recv() {
                        // Drain stale requests per clip (latest-wins per clip so multi-clip same-asset PiP all decode)
                        let mut batch: HashMap<Uuid, DecodeRequest> = HashMap::new();
                        let cur_gen = worker_gen.load(Ordering::Relaxed);
                        if first.gen != cur_gen {
                            let _ = worker_tx.send(DecodeResult {
                                key: first.key,
                                gen: first.gen,
                                image: None,
                            });
                        } else {
                            batch.insert(first.clip_id, first);
                        }
                        while let Ok(newer) = worker_rx.try_recv() {
                            let cur_gen = worker_gen.load(Ordering::Relaxed);
                            if newer.gen != cur_gen {
                                let _ = worker_tx.send(DecodeResult {
                                    key: newer.key,
                                    gen: newer.gen,
                                    image: None,
                                });
                                continue;
                            }
                            let clip_id = newer.clip_id;
                            let new_key = newer.key;
                            if let Some(dropped) = batch.insert(clip_id, newer) {
                                if dropped.key != new_key {
                                    let _ = worker_tx.send(DecodeResult {
                                        key: dropped.key,
                                        gen: dropped.gen,
                                        image: None,
                                    });
                                }
                            }
                        }
                        for req in batch.into_values() {
                            if req.gen != worker_gen.load(Ordering::Relaxed) {
                                let _ = worker_tx.send(DecodeResult {
                                    key: req.key,
                                    gen: req.gen,
                                    image: None,
                                });
                                continue;
                            }
                            let cur_backend = Arc::clone(
                                &worker_shared.read().unwrap_or_else(|e| e.into_inner()),
                            );
                            let frame = cur_backend
                                .decode_frame_cancellable(
                                    &req.asset,
                                    req.time_us,
                                    req.key.max_width,
                                    &worker_gen,
                                    req.gen,
                                )
                                .ok()
                                .flatten();
                            let image = if req.gen != worker_gen.load(Ordering::Relaxed) {
                                None
                            } else {
                                frame.map(|f| {
                                    let img = if req.asset.kind == MediaKind::Video {
                                        rgba_frame_to_color_image_opaque(&f)
                                    } else {
                                        rgba_frame_to_color_image(&f)
                                    };
                                    Arc::new(img)
                                })
                            };
                            let has_img = image.is_some();
                            let _ = worker_tx.send(DecodeResult {
                                key: req.key,
                                gen: req.gen,
                                image,
                            });
                            if has_img {
                                worker_ctx.request_repaint();
                            }
                        }
                    }
                });
        }

        let (import_job_tx, import_job_rx) = crossbeam_channel::unbounded::<ImportJob>();
        let (import_res_tx, import_res_rx) = crossbeam_channel::unbounded::<ImportEvent>();
        let import_workers = cpu_threads.clamp(2, 6);
        for _ in 0..import_workers {
            let rx = import_job_rx.clone();
            let tx = import_res_tx.clone();
            let imp_shared = Arc::clone(&shared_backend);
            let imp_ctx = egui_ctx.clone();
            thread::spawn(move || {
                while let Ok(job) = rx.recv() {
                    let cur_backend =
                        Arc::clone(&imp_shared.read().unwrap_or_else(|e| e.into_inner()));
                    match job {
                        ImportJob::ProbeAndThumb { path, project_gen } => {
                            match cur_backend.probe_asset(&path) {
                                Ok(asset) => {
                                    let wants_thumb =
                                        asset.has_video || asset.kind == MediaKind::Image;
                                    let asset_for_thumb = if wants_thumb {
                                        Some(asset.clone())
                                    } else {
                                        None
                                    };
                                    let _ = tx.send(ImportEvent::AssetProbed {
                                        asset,
                                        project_gen,
                                    });
                                    imp_ctx.request_repaint();

                                    if let Some(a) = asset_for_thumb {
                                        let thumb_time = (a.duration_us / 4).min(1_000_000);
                                        if let Ok(frame) =
                                            cur_backend.decode_frame(&a, thumb_time, 160)
                                        {
                                            let _ = tx.send(ImportEvent::ThumbnailReady {
                                                asset_id: a.id,
                                                frame,
                                                project_gen,
                                            });
                                            imp_ctx.request_repaint();
                                        }
                                    }
                                }
                                Err(e) => {
                                    tracing::warn!("Error importando {}: {e}", path.display());
                                    let _ = tx.send(ImportEvent::Failed { path, project_gen });
                                    imp_ctx.request_repaint();
                                }
                            }
                        }
                        ImportJob::ThumbOnly { asset, project_gen } => {
                            if asset.has_video || asset.kind == MediaKind::Image {
                                let thumb_time = (asset.duration_us / 4).min(1_000_000);
                                if let Ok(frame) =
                                    cur_backend.decode_frame(&asset, thumb_time, 160)
                                {
                                    let _ = tx.send(ImportEvent::ThumbnailReady {
                                        asset_id: asset.id,
                                        frame,
                                        project_gen,
                                    });
                                    imp_ctx.request_repaint();
                                }
                            }
                        }
                    }
                }
            });
        }

        let (asset_job_tx, asset_job_rx) = crossbeam_channel::unbounded::<MediaAsset>();
        let (asset_meta_tx, asset_meta_rx) = crossbeam_channel::unbounded::<AssetAnalysisEvent>();
        let analysis_workers = cpu_threads.clamp(2, 3);
        for _ in 0..analysis_workers {
            let rx = asset_job_rx.clone();
            let tx = asset_meta_tx.clone();
            let meta_shared = Arc::clone(&shared_backend);
            let meta_ctx = egui_ctx.clone();
            thread::spawn(move || {
                while let Ok(asset) = rx.recv() {
                    let cur_backend =
                        Arc::clone(&meta_shared.read().unwrap_or_else(|e| e.into_inner()));
                    if asset.has_audio {
                        if let Ok(peaks) = extract_audio_waveform(&cur_backend.ffmpeg_path, &asset)
                        {
                            let _ = tx.send(AssetAnalysisEvent::Waveform {
                                asset_id: asset.id,
                                peaks,
                            });
                            meta_ctx.request_repaint();
                        }
                    }
                    if asset.has_video || asset.kind == MediaKind::Image {
                        for t in
                            filmstrip_timestamps(asset.duration_us, asset.kind == MediaKind::Image)
                        {
                            if let Ok(frame) = cur_backend.decode_frame(&asset, t, 160) {
                                let _ = tx.send(AssetAnalysisEvent::FilmstripFrame {
                                    asset_id: asset.id,
                                    time_us: t,
                                    frame,
                                });
                                meta_ctx.request_repaint();
                            }
                        }
                    }
                }
            });
        }

        let proxies_dir = persistence::default_proxies_dir();
        let (proxy_job_tx, proxy_job_rx) = crossbeam_channel::unbounded::<ProxyJob>();
        let (proxy_res_tx, proxy_res_rx) = crossbeam_channel::unbounded::<ProxyEvent>();
        let proxy_shared = Arc::clone(&shared_backend);
        let proxy_ctx = egui_ctx.clone();
        let _ = thread::Builder::new()
            .name("yuicut-proxy-worker".into())
            .spawn(move || {
                while let Ok(job) = proxy_job_rx.recv() {
                    let cur_backend =
                        Arc::clone(&proxy_shared.read().unwrap_or_else(|e| e.into_inner()));
                    match yuicut_media::generate_video_proxy(
                        &cur_backend.ffmpeg_path,
                        &job.src_path,
                        &job.dst_path,
                    ) {
                        Ok(()) => {
                            let (width, height) = cur_backend
                                .probe_asset(&job.dst_path)
                                .map(|a| (a.width, a.height))
                                .unwrap_or((0, 0));
                            let _ = proxy_res_tx.send(ProxyEvent::Ready {
                                asset_id: job.asset_id,
                                proxy_path: job.dst_path,
                                width,
                                height,
                                proxy_cache_gen: job.proxy_cache_gen,
                                project_gen: job.project_gen,
                            });
                        }
                        Err(e) => {
                            let _ = proxy_res_tx.send(ProxyEvent::Failed {
                                asset_id: job.asset_id,
                                error: e.to_string(),
                                proxy_cache_gen: job.proxy_cache_gen,
                                project_gen: job.project_gen,
                            });
                        }
                    }
                    proxy_ctx.request_repaint();
                }
            });

        let untitled = crate::i18n::strings(prefs.language).untitled_project;
        let project = Project::new_default(untitled);
        let default_codec = available_gpu_codecs
            .first()
            .map(|g| g.codec)
            .unwrap_or(ExportCodec::H264Cpu);
        let initial_preview_max_width = prefs.default_preview_max_width;

        Self {
            project,
            project_path: None,
            history: HistoryStack::new(100),
            project_dirty: false,
            autosave_dirty: false,
            autosave_path,
            last_autosave_at: Instant::now(),
            pending_autosave_recovery: false,
            pending_confirm: None,
            allow_close_now: false,
            last_window_title: String::new(),
            inspector_edit_session: None,
            missing_asset_ids: HashSet::new(),
            selected_clip_id: None,
            selected_clip_ids: Vec::new(),
            clipboard_clips: Vec::new(),
            clipboard_attributes: None,
            context_clip_id: None,
            context_marker_id: None,
            context_empty_gap: None,
            context_keyframe: None,
            timeline_tracks_rect: None,
            timeline_base_y: 0.0,
            pending_drop_batches: Vec::new(),
            left_tab: LeftTab::Media,
            playhead_us: 0,
            is_playing: false,
            playback_anchor: None,
            zoom_px_per_sec: 80.0,
            timeline_viewport_width: 800.0,
            scroll_x_px: 0.0,
            scroll_y_px: 0.0,
            vu_level_l: 0.0,
            vu_level_r: 0.0,
            vu_last_tick: Instant::now(),
            snap_enabled: true,
            auto_close_gaps: true,
            auto_crossfade: true,
            snap_guide_us: None,
            preview_max_width: initial_preview_max_width,
            preview_volume: 1.0,
            preview_muted: false,
            drag: TimelineDrag::None,
            split_pill_y_offset: 22.0,
            dragging_asset_id: None,
            preview_text_drag: None,
            preview_clip_drag: None,
            editing_preview_text: None,
            available_fonts,
            loaded_font_families: HashMap::new(),
            font_defs: egui::FontDefinitions::default(),
            backend,
            shared_backend,
            ffmpeg_ready,
            startup_probing: true,
            startup_probe_rx: Some(startup_rx),
            available_gpu_codecs,
            cpu_threads,
            decode_tx: req_tx,
            decode_rx: res_rx,
            decode_gen,
            live_playhead_us,
            pending_keys: HashSet::new(),
            import_job_tx,
            import_res_rx,
            pending_imports: 0,
            asset_job_tx,
            asset_meta_rx,
            analyzed_asset_ids: HashSet::new(),
            proxies_dir,
            proxy_paths: HashMap::new(),
            proxy_generating: HashSet::new(),
            proxy_cache_gen: 0,
            project_gen: 0,
            proxy_job_tx,
            proxy_res_rx,
            frame_cache: FrameCache::new(256),
            preview_textures: HashMap::new(),
            thumb_textures: HashMap::new(),
            filmstrip_textures: HashMap::new(),
            audio_waveforms: HashMap::new(),
            retired_textures: Vec::new(),
            audio_player: AudioPlayer::new(),
            video_streams: HashMap::new(),
            egui_ctx,
            media_filter_open: false,
            media_date_sort: MediaDateSort::None,
            media_type_filter: MediaTypeFilter::All,
            media_search_query: String::new(),
            selected_media_ids: Vec::new(),
            media_last_selected_id: None,
            media_marquee: None,
            startup_maximize_frames: 2,
            prefs,
            prefs_path,
            preferences_modal_open: false,
            help_modal_open: false,
            help_modal_tab: HelpModalTab::Shortcuts,
            export_modal: ExportModalState {
                open: false,
                video_title: untitled.into(),
                output_dir: String::new(),
                active_export_path: None,
                width: 1920,
                height: 1080,
                fps: 30.0,
                codec: default_codec,
                format: ExportFormat::Mp4H264,
                user_selected_cpu: false,
                crf: 22,
                discord_compress_20mb: false,
                scope: ExportScope::FullTimeline,
                state: ExportState::Idle,
            },
            export_rx: None,
            export_cancel: None,
            whisper_rx: None,
            whisper_cancel: None,
            whisper_status: None,
            whisper_running: false,
        }
    }

    fn apply_startup_probe_result(&mut self, res: StartupProbeResult) {
        let is_running = self.is_export_running();
        let probed = Arc::new(res.backend);
        self.ffmpeg_ready = res.ffmpeg_ready;
        self.available_gpu_codecs = probed.available_gpu_codecs();
        if !is_running {
            if !self.export_modal.user_selected_cpu {
                self.export_modal.codec = self
                    .available_gpu_codecs
                    .first()
                    .map(|g| g.codec)
                    .unwrap_or(ExportCodec::H264Cpu);
            }
            if !self.available_gpu_codecs.is_empty()
                && matches!(
                    self.export_modal.state,
                    ExportState::GpuUnavailableAskCpu { .. }
                )
            {
                self.export_modal.state = ExportState::Idle;
            }
        }
        if let Ok(mut guard) = self.shared_backend.write() {
            *guard = Arc::clone(&probed);
        }
        self.backend = probed;
        if let Some(fonts) = res.available_fonts {
            self.available_fonts = fonts;
        }
    }

    pub fn finish_startup_probe_blocking(&mut self) {
        if !self.startup_probing {
            return;
        }
        let rx = self.startup_probe_rx.take();
        let res = rx.and_then(|r| r.recv().ok());
        self.startup_probing = false;
        if let Some(res) = res {
            self.apply_startup_probe_result(res);
        }
    }

    pub fn recheck_ffmpeg(&mut self) {
        self.startup_probing = false;
        self.startup_probe_rx = None;
        let discovered = Arc::new(FfmpegCliBackend::discover());
        let is_running = self.is_export_running();
        let no_ffmpeg_msg = self.t().export_err_no_ffmpeg;
        self.ffmpeg_ready = discovered.is_available();
        self.available_gpu_codecs = discovered.available_gpu_codecs();
        if !is_running {
            if !self.export_modal.user_selected_cpu {
                self.export_modal.codec = self
                    .available_gpu_codecs
                    .first()
                    .map(|g| g.codec)
                    .unwrap_or(ExportCodec::H264Cpu);
            }
            if !self.available_gpu_codecs.is_empty()
                && matches!(
                    self.export_modal.state,
                    ExportState::GpuUnavailableAskCpu { .. }
                )
            {
                self.export_modal.state = ExportState::Idle;
            }
            if self.ffmpeg_ready
                && matches!(&self.export_modal.state, ExportState::Error(msg) if msg == no_ffmpeg_msg)
            {
                self.export_modal.state = ExportState::Idle;
            }
        }
        if let Ok(mut guard) = self.shared_backend.write() {
            *guard = Arc::clone(&discovered);
        }
        self.backend = discovered;
        self.pending_keys.clear();
        if self.ffmpeg_ready {
            let missing_thumbs: Vec<MediaAsset> = self
                .project
                .assets
                .iter()
                .filter(|a| {
                    (a.has_video || a.kind == MediaKind::Image)
                        && !self.missing_asset_ids.contains(&a.id)
                        && !self.thumb_textures.contains_key(&a.id)
                })
                .cloned()
                .collect();
            for asset in missing_thumbs {
                self.queue_thumbnail(asset);
            }
            let missing_analysis: HashSet<Uuid> = self
                .project
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .filter_map(|c| c.asset_id())
                .filter(|id| {
                    if self.missing_asset_ids.contains(id) {
                        return false;
                    }
                    let Some(asset) = self.project.find_asset(*id) else {
                        return false;
                    };
                    let needs_wave = asset.has_audio && !self.audio_waveforms.contains_key(id);
                    let needs_strip = (asset.has_video || asset.kind == MediaKind::Image)
                        && !self.filmstrip_textures.contains_key(id);
                    needs_wave || needs_strip
                })
                .collect();
            for id in missing_analysis {
                self.analyzed_asset_ids.remove(&id);
                self.ensure_asset_analyzed(id);
            }
            if self.is_playing {
                self.restart_audio_from_playhead();
            }
        }
    }

    pub fn font_family_for_path(
        &mut self,
        ctx: &Context,
        font_path: Option<&str>,
    ) -> egui::FontFamily {
        let Some(path_str) = font_path.map(str::trim).filter(|s| !s.is_empty()) else {
            return egui::FontFamily::Proportional;
        };
        if let Some(fam) = self.loaded_font_families.get(path_str) {
            return fam.clone();
        }
        let Ok(bytes) = std::fs::read(path_str) else {
            self.loaded_font_families
                .insert(path_str.to_string(), egui::FontFamily::Proportional);
            return egui::FontFamily::Proportional;
        };
        let fam_name = format!("user_font_{}", self.loaded_font_families.len());
        self.font_defs.font_data.insert(
            fam_name.clone(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        let mut chain = vec![fam_name.clone()];
        if let Some(defaults) = self.font_defs.families.get(&egui::FontFamily::Proportional) {
            chain.extend(defaults.iter().cloned());
        }
        let family = egui::FontFamily::Name(fam_name.into());
        self.font_defs.families.insert(family.clone(), chain);
        ctx.set_fonts(self.font_defs.clone());
        self.loaded_font_families
            .insert(path_str.to_string(), family.clone());
        family
    }

    pub fn poll_background_tasks(&mut self, ctx: &Context) {
        self.live_playhead_us
            .store(self.playhead_us, Ordering::Relaxed);

        if !self.retired_textures.is_empty() {
            self.retired_textures.retain_mut(|(frames, _)| {
                *frames = frames.saturating_sub(1);
                *frames > 0
            });
            if !self.retired_textures.is_empty() {
                ctx.request_repaint();
            }
        }

        let mut startup_done = false;
        let mut startup_result = None;
        if let Some(rx) = &self.startup_probe_rx {
            match rx.try_recv() {
                Ok(res) => {
                    startup_result = Some(res);
                    startup_done = true;
                }
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    startup_done = true;
                }
                Err(crossbeam_channel::TryRecvError::Empty) => {}
            }
        }
        if startup_done {
            self.startup_probing = false;
            self.startup_probe_rx = None;
        }
        if let Some(res) = startup_result {
            self.apply_startup_probe_result(res);
            ctx.request_repaint();
        }

        // 1. Poll decoded frames (insert into cache & clear pending keys)
        let cur_decode_gen = self.decode_gen.load(Ordering::Relaxed);
        while let Ok(res) = self.decode_rx.try_recv() {
            self.pending_keys.remove(&res.key);
            if res.gen != cur_decode_gen || res.key.max_width != self.preview_max_width {
                continue;
            }
            if self.project.find_asset(res.key.asset_id).is_none() {
                continue;
            }
            if let Some(img) = res.image {
                self.frame_cache.insert(res.key, img);
            }
        }

        // 1a. Poll parallel background media imports & thumbnails
        let mut imported_any = false;
        while let Ok(ev) = self.import_res_rx.try_recv() {
            match ev {
                ImportEvent::AssetProbed { asset, project_gen } => {
                    if project_gen != self.project_gen {
                        continue;
                    }
                    self.pending_imports = self.pending_imports.saturating_sub(1);
                    let asset_id = asset.id;
                    let asset_path = asset.path.clone();
                    let should_auto_proxy = self.prefs.auto_proxy_over_1080p
                        && asset.kind == MediaKind::Video
                        && (asset.width > 1920 || asset.height > 1080);
                    self.project.assets.push(asset);
                    if should_auto_proxy {
                        self.queue_proxy_for_asset(asset_id);
                    }
                    'resolve_probed: for batch in &mut self.pending_drop_batches {
                        if batch.project_gen == project_gen {
                            for slot in &mut batch.slots {
                                if slot.1.is_none() && slot.0 == asset_path {
                                    slot.1 = Some(Some(asset_id));
                                    break 'resolve_probed;
                                }
                            }
                        }
                    }
                    imported_any = true;
                }
                ImportEvent::ThumbnailReady {
                    asset_id,
                    frame,
                    project_gen,
                } => {
                    if project_gen != self.project_gen {
                        continue;
                    }
                    if self.project.find_asset(asset_id).is_none() {
                        continue;
                    }
                    let img = rgba_frame_to_color_image(&frame);
                    let tex = ctx.load_texture(
                        format!("thumb_{asset_id}"),
                        img,
                        TextureOptions::LINEAR,
                    );
                    self.thumb_textures.insert(asset_id, tex);
                }
                ImportEvent::Failed { path, project_gen } => {
                    if project_gen != self.project_gen {
                        continue;
                    }
                    self.pending_imports = self.pending_imports.saturating_sub(1);
                    'resolve_failed: for batch in &mut self.pending_drop_batches {
                        if batch.project_gen == project_gen {
                            for slot in &mut batch.slots {
                                if slot.1.is_none() && slot.0 == path {
                                    slot.1 = Some(None);
                                    break 'resolve_failed;
                                }
                            }
                        }
                    }
                }
            }
        }
        if imported_any {
            self.mark_dirty();
            self.sync_project_specs_from_timeline();
        }
        if !self.pending_drop_batches.is_empty() {
            let cur_gen = self.project_gen;
            self.pending_drop_batches
                .retain(|b| b.project_gen == cur_gen);
            let mut completed = Vec::new();
            let mut remaining = Vec::new();
            for batch in self.pending_drop_batches.drain(..) {
                let all_resolved = batch.slots.iter().all(|(_, res)| res.is_some());
                if all_resolved {
                    completed.push(batch);
                } else {
                    remaining.push(batch);
                }
            }
            self.pending_drop_batches = remaining;
            if !completed.is_empty() {
                let mut inserted_any = false;
                let before = self.project.clone();
                let mut affected_tracks = Vec::new();
                let mut analyzed_ids = Vec::new();
                let mut last_clip_id = None;
                for batch in completed {
                    let mut cursor_us = batch.start_time_us.max(0);
                    for (_, resolved) in batch.slots {
                        let Some(Some(asset_id)) = resolved else {
                            continue;
                        };
                        let Some(asset) = self.project.find_asset(asset_id).cloned() else {
                            continue;
                        };
                        let expected_kind = match asset.kind {
                            MediaKind::Audio => TrackKind::Audio,
                            _ => TrackKind::Video,
                        };
                        let preferred = batch.target_track_idx;
                        let target_ti = if preferred < self.project.tracks.len()
                            && !self.project.tracks[preferred].locked
                            && self.project.tracks[preferred].kind == expected_kind
                        {
                            Some(preferred)
                        } else {
                            self.project
                                .tracks
                                .iter()
                                .enumerate()
                                .filter(|(_, t)| !t.locked && t.kind == expected_kind)
                                .min_by_key(|(i, _)| (*i as isize - preferred as isize).unsigned_abs())
                                .map(|(i, _)| i)
                        };
                        let Some(ti) = target_ti else {
                            continue;
                        };
                        if let Ok(clip_id) =
                            add_media_clip_to_track(&mut self.project, ti, asset_id, cursor_us)
                        {
                            cursor_us += asset.duration_us.max(MIN_CLIP_DURATION_US);
                            inserted_any = true;
                            last_clip_id = Some(clip_id);
                            if !affected_tracks.contains(&ti) {
                                affected_tracks.push(ti);
                            }
                            if !analyzed_ids.contains(&asset_id) {
                                analyzed_ids.push(asset_id);
                            }
                        }
                    }
                }
                if inserted_any {
                    self.history.push(before);
                    self.mark_dirty();
                    for ti in affected_tracks {
                        yuicut_core::sync_transitions_on_track(
                            &mut self.project,
                            ti,
                            self.auto_crossfade,
                        );
                    }
                    for aid in analyzed_ids {
                        self.ensure_asset_analyzed(aid);
                    }
                    if let Some(cid) = last_clip_id {
                        self.select_single_clip(cid);
                    }
                    self.sync_project_specs_from_timeline();
                    self.restart_audio_from_playhead();
                }
            }
        }

        // 1a2. Poll background 720p proxy generation results
        let mut ready_proxies = Vec::new();
        while let Ok(ev) = self.proxy_res_rx.try_recv() {
            match ev {
                ProxyEvent::Ready {
                    asset_id,
                    proxy_path,
                    width,
                    height,
                    proxy_cache_gen,
                    project_gen,
                } => {
                    if proxy_cache_gen != self.proxy_cache_gen || project_gen != self.project_gen {
                        continue;
                    }
                    self.proxy_generating.remove(&asset_id);
                    if self.project.find_asset(asset_id).is_some() && proxy_path.is_file() {
                        self.proxy_paths
                            .insert(asset_id, (proxy_path, width, height));
                        if self.prefs.use_proxies {
                            ready_proxies.push(asset_id);
                        }
                    }
                }
                ProxyEvent::Failed {
                    asset_id,
                    error,
                    proxy_cache_gen,
                    project_gen,
                } => {
                    if proxy_cache_gen != self.proxy_cache_gen || project_gen != self.project_gen {
                        continue;
                    }
                    self.proxy_generating.remove(&asset_id);
                    tracing::warn!("proxy generation failed for {}: {}", asset_id, error);
                }
            }
        }
        for asset_id in ready_proxies {
            self.invalidate_asset_preview_cache(asset_id);
        }

        // 1b. Poll background waveform & filmstrip frames
        while let Ok(ev) = self.asset_meta_rx.try_recv() {
            match ev {
                AssetAnalysisEvent::Waveform { asset_id, peaks } => {
                    if self.project.find_asset(asset_id).is_none() {
                        continue;
                    }
                    self.audio_waveforms.insert(asset_id, peaks);
                }
                AssetAnalysisEvent::FilmstripFrame {
                    asset_id,
                    time_us,
                    frame,
                } => {
                    if self.project.find_asset(asset_id).is_none() {
                        continue;
                    }
                    let img = rgba_frame_to_color_image(&frame);
                    let tex = ctx.load_texture(
                        format!("filmstrip_{}_{}", asset_id, time_us),
                        img,
                        TextureOptions::LINEAR,
                    );
                    let list = self.filmstrip_textures.entry(asset_id).or_default();
                    list.push((time_us, tex));
                    list.sort_by_key(|(t, _)| *t);
                }
            }
        }

        // 2. Poll export progress
        if let Some(rx) = &self.export_rx {
            let mut finished = false;
            loop {
                match rx.try_recv() {
                    Ok(msg) => match msg {
                        Ok(prog) => {
                            if prog.fraction >= 1.0 {
                                let out_path = self
                                    .export_modal
                                    .active_export_path
                                    .clone()
                                    .or_else(|| self.export_modal.resolved_output_path())
                                    .unwrap_or_else(|| PathBuf::from("export.mp4"));
                                let file_size_bytes =
                                    std::fs::metadata(&out_path).ok().map(|m| m.len());
                                self.export_modal.state = ExportState::Done {
                                    output_path: out_path,
                                    file_size_bytes,
                                };
                                export::play_export_complete_sound();
                                finished = true;
                                break;
                            } else {
                                self.export_modal.state = ExportState::Running { progress: prog };
                            }
                        }
                        Err(err) => {
                            if err.contains(EXPORT_CANCELLED_ERR)
                                || self
                                    .export_cancel
                                    .as_ref()
                                    .is_some_and(|h| h.is_cancelled())
                            {
                                self.export_modal.state = ExportState::Cancelled;
                            } else if let Some(reason) = err.strip_prefix("GPU_EXPORT_FAILED:") {
                                self.export_modal.state = ExportState::GpuUnavailableAskCpu {
                                    reason: reason.trim().to_string(),
                                };
                            } else {
                                self.export_modal.state = ExportState::Error(err);
                            }
                            finished = true;
                            break;
                        }
                    },
                    Err(crossbeam_channel::TryRecvError::Empty) => break,
                    Err(crossbeam_channel::TryRecvError::Disconnected) => {
                        if self
                            .export_cancel
                            .as_ref()
                            .is_some_and(|h| h.is_cancelled())
                        {
                            self.export_modal.state = ExportState::Cancelled;
                        } else if matches!(self.export_modal.state, ExportState::Running { .. }) {
                            self.export_modal.state = ExportState::Error(
                                "Export thread terminated unexpectedly".to_string(),
                            );
                        }
                        finished = true;
                        break;
                    }
                }
            }
            if finished {
                self.export_rx = None;
                self.export_cancel = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }

        // 2a. Poll offline Whisper subtitle generation
        let mut whisper_event: Option<WhisperEvent> = None;
        let mut whisper_disconnected = false;
        if let Some(rx) = &self.whisper_rx {
            match rx.try_recv() {
                Ok(ev) => whisper_event = Some(ev),
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    whisper_disconnected = true;
                }
                Err(crossbeam_channel::TryRecvError::Empty) => {}
            }
        }
        if let Some(ev) = whisper_event {
            self.whisper_running = false;
            self.whisper_rx = None;
            self.whisper_cancel = None;
            match ev {
                WhisperEvent::Finished {
                    clip_start_us,
                    clip_dur_us,
                    speed,
                    project_gen,
                    srt,
                } => {
                    if project_gen == self.project_gen {
                        let cues = yuicut_core::srt::parse_srt(&srt);
                        if cues.is_empty() {
                            self.whisper_status =
                                Some(self.t().whisper_status_empty.to_string());
                        } else {
                            let before = self.project.clone();
                            let track_idx = self
                                .project
                                .tracks
                                .iter()
                                .position(|t| t.kind == TrackKind::Text && !t.locked)
                                .unwrap_or_else(|| {
                                    yuicut_core::insert_track_at(
                                        &mut self.project,
                                        0,
                                        TrackKind::Text,
                                    )
                                });
                            let mut inserted = 0usize;
                            let spd = (speed as f64).max(0.01);
                            for cue in &cues {
                                let local_start = ((cue.start_us as f64 / spd).round() as TimeUs)
                                    .clamp(0, clip_dur_us);
                                let local_end = ((cue.end_us as f64 / spd).round() as TimeUs)
                                    .clamp(0, clip_dur_us);
                                if local_end <= local_start {
                                    continue;
                                }
                                let mut style = TextStyle::title_center(&cue.text);
                                style.pos_x = 0.5;
                                style.pos_y = 0.88;
                                style.font_size = 40.0;
                                style.outline_width = 2.5;
                                style.bg_enabled = false;

                                let label = cue
                                    .text
                                    .lines()
                                    .map(str::trim)
                                    .find(|l| !l.is_empty())
                                    .map(|l| {
                                        let mut chars = l.chars();
                                        let short: String = chars.by_ref().take(24).collect();
                                        if chars.next().is_some() {
                                            format!("{short}...")
                                        } else {
                                            short
                                        }
                                    })
                                    .unwrap_or_else(|| "Subtitle".to_string());

                                let start_us = (clip_start_us + local_start).max(0);
                                let dur = (local_end - local_start)
                                    .max(yuicut_core::MIN_CLIP_DURATION_US);
                                if yuicut_core::add_text_clip_to_track(
                                    &mut self.project,
                                    track_idx,
                                    label,
                                    style,
                                    start_us,
                                    dur,
                                )
                                .is_ok()
                                {
                                    inserted += 1;
                                }
                            }
                            if inserted > 0 {
                                self.history.push(before);
                                self.mark_dirty();
                                self.whisper_status =
                                    Some(self.t().fmt_whisper_done(inserted));
                            } else {
                                self.project = before;
                                self.whisper_status =
                                    Some(self.t().whisper_status_empty.to_string());
                            }
                        }
                    }
                    ctx.request_repaint();
                }
                WhisperEvent::Failed {
                    project_gen,
                    message,
                } => {
                    if project_gen == self.project_gen {
                        self.whisper_status = Some(message);
                    }
                    ctx.request_repaint();
                }
                WhisperEvent::Cancelled { project_gen } => {
                    if project_gen == self.project_gen {
                        self.whisper_status = None;
                    }
                    ctx.request_repaint();
                }
            }
        } else if whisper_disconnected {
            self.whisper_running = false;
            self.whisper_rx = None;
            self.whisper_cancel = None;
        }

        // 2b. Periodic portable autosave (every 60s when dirty)
        self.tick_autosave();

        // 3. Advance playhead if playing (monotonic anchor synced with audio & native-FPS video startup)
        if self.is_playing {
            let total = self.project.total_duration_us();
            if total <= 0 {
                self.stop_playback();
            } else {
                let ready = self.playback_anchor.is_some()
                    || (self.audio_player.is_ready() && self.all_video_streams_ready());
                if ready {
                    let now = Instant::now();
                    let (anchor_t, anchor_us) =
                        *self.playback_anchor.get_or_insert((now, self.playhead_us));
                    self.playhead_us =
                        anchor_us + now.duration_since(anchor_t).as_micros() as TimeUs;
                    self.live_playhead_us
                        .store(self.playhead_us, Ordering::Relaxed);
                    if self.playhead_us >= total {
                        self.playhead_us = total;
                        self.live_playhead_us
                            .store(self.playhead_us, Ordering::Relaxed);
                        self.stop_playback();
                    } else {
                        let fps = self.active_media_fps();
                        let interval_ms = ((1000.0 / fps).round() as u64).clamp(8, 16);
                        ctx.request_repaint_after(Duration::from_millis(interval_ms));
                    }
                } else {
                    self.playback_anchor = None;
                    ctx.request_repaint_after(Duration::from_millis(8));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_inspector_undo_redo_grouping_and_discrete() {
        let ctx = Context::default();
        let mut app = YuiCutApp::new_for_test(ctx);
        let t1 = app.project.first_track_index(TrackKind::Text).unwrap();
        let clip_id = add_text_clip_to_track(
            &mut app.project,
            t1,
            "Hola",
            TextStyle::title_center("Hola"),
            0,
            secs_to_us(3.0),
        )
        .unwrap();
        app.select_single_clip(clip_id);
        assert!(!app.history.can_undo());

        // Continuous drag of opacity across 3 frames -> ONE undo snapshot
        for op in [0.8_f32, 0.5, 0.25] {
            let mut edited = app.project.find_clip(clip_id).unwrap().1.clone();
            edited.opacity = op;
            app.commit_inspector_edit(clip_id, edited, false, Some("opacity"), false);
        }
        assert!(app.project_dirty);
        assert!((app.project.find_clip(clip_id).unwrap().1.opacity - 0.25).abs() < 1e-4);

        // End gesture
        app.sync_inspector_edit_session(clip_id, None);

        // Discrete preset edit -> separate snapshot
        let mut edited = app.project.find_clip(clip_id).unwrap().1.clone();
        edited.fade_in_us = secs_to_us(1.0);
        app.commit_inspector_edit(clip_id, edited, true, None, false);

        // Undo discrete -> opacity stays 0.25, fade_in reverts to 0
        app.undo();
        assert_eq!(app.project.find_clip(clip_id).unwrap().1.fade_in_us, 0);
        assert!((app.project.find_clip(clip_id).unwrap().1.opacity - 0.25).abs() < 1e-4);

        // Undo grouped continuous drag -> opacity reverts all the way to 1.0 in ONE step
        app.undo();
        assert!((app.project.find_clip(clip_id).unwrap().1.opacity - 1.0).abs() < 1e-4);
        assert!(!app.history.can_undo());

        // Redo grouped edit -> opacity back to 0.25
        app.redo();
        assert!((app.project.find_clip(clip_id).unwrap().1.opacity - 0.25).abs() < 1e-4);
    }

    #[test]
    fn test_dirty_state_and_portable_autosave_lifecycle() {
        let tmp_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/yuicut_test_autosave");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let autosave_file = tmp_dir.join("yuicut_autosave.json");

        let ctx = Context::default();
        let mut app = YuiCutApp::new_for_test(ctx.clone());
        app.autosave_path = Some(autosave_file.clone());

        assert!(!app.project_dirty);
        assert!(!app.window_title().contains('*'));

        app.add_text_preset("Prueba", TextStyle::title_center("Prueba"));
        assert!(app.project_dirty);
        assert!(app.autosave_dirty);
        assert!(app.window_title().contains('*'));

        assert!(app.write_autosave_now());
        assert!(autosave_file.exists());
        assert!(!app.autosave_dirty);

        // Simulate restart recovering autosave
        let mut restored = YuiCutApp::new_for_test(ctx);
        restored.autosave_path = Some(autosave_file.clone());
        restored.pending_autosave_recovery = true;
        restored.restore_autosave();
        assert!(!restored.pending_autosave_recovery);
        assert!(restored.project_dirty);
        assert_eq!(restored.project.tracks[0].clips.len(), 1);

        // Clean save / exit removes autosave
        restored.mark_clean();
        restored.remove_autosave_file();
        assert!(!autosave_file.exists());
        assert!(!restored.project_dirty);
        assert!(!restored.window_title().contains('*'));

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_missing_media_detection_sibling_relink_and_export_block() {
        let tmp_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/yuicut_test_relink");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let old_dir = tmp_dir.join("old");
        let new_dir = tmp_dir.join("new");
        std::fs::create_dir_all(&new_dir).unwrap();

        let new_a = new_dir.join("clip_a.mp4");
        let new_b = new_dir.join("clip_b.mp4");
        std::fs::write(&new_a, b"fake_a").unwrap();
        std::fs::write(&new_b, b"fake_b").unwrap();

        let asset_a = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip_a.mp4".into(),
            path: old_dir.join("clip_a.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(2.0),
            width: 1280,
            height: 720,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let asset_b = MediaAsset {
            id: Uuid::new_v4(),
            name: "clip_b.mp4".into(),
            path: old_dir.join("clip_b.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(2.0),
            width: 1280,
            height: 720,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            modified_at_secs: None,
        };
        let id_a = asset_a.id;
        let id_b = asset_b.id;

        let mut proj = Project::new_default("Relink_Test");
        proj.assets.push(asset_a);
        proj.assets.push(asset_b);
        let v1 = proj.first_track_index(TrackKind::Video).unwrap();
        append_media_clip(&mut proj, v1, id_a).unwrap();

        let ctx = Context::default();
        let mut app = YuiCutApp::new_for_test(ctx);
        app.load_project_into_state(proj, None);

        assert!(app.is_asset_missing(id_a));
        assert!(app.is_asset_missing(id_b));
        assert_eq!(app.missing_timeline_assets().len(), 1);

        // Pre-export validation must block export before invoking FFmpeg
        app.ffmpeg_ready = true;
        app.export_modal.video_title = "test".into();
        app.export_modal.output_dir = tmp_dir.to_string_lossy().into_owned();
        app.start_export();
        match &app.export_modal.state {
            ExportState::Error(msg) => assert!(msg.to_lowercase().contains("missing")),
            other => panic!("expected missing media export error, got {other:?}"),
        }

        // Relinking clip_a auto-resolves sibling clip_b in the same folder
        let relinked = app.relink_missing_asset(id_a, new_a.clone());
        assert_eq!(relinked, 2);
        assert!(!app.is_asset_missing(id_a));
        assert!(!app.is_asset_missing(id_b));
        assert_eq!(app.project.find_asset(id_a).unwrap().path, new_a);
        assert_eq!(app.project.find_asset(id_b).unwrap().path, new_b);
        assert!(app.missing_timeline_assets().is_empty());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_group_move_clamps_to_zero_and_respects_locked_tracks() {
        let ctx = Context::default();
        let mut app = YuiCutApp::new_for_test(ctx);
        let t1 = app.project.first_track_index(TrackKind::Text).unwrap();
        let c1 = add_text_clip_to_track(
            &mut app.project,
            t1,
            "A",
            TextStyle::title_center("A"),
            secs_to_us(1.0),
            secs_to_us(1.0),
        )
        .unwrap();
        let c2 = add_text_clip_to_track(
            &mut app.project,
            t1,
            "B",
            TextStyle::title_center("B"),
            secs_to_us(3.0),
            secs_to_us(1.0),
        )
        .unwrap();
        let v1 = app.project.first_track_index(TrackKind::Video).unwrap();
        let a = MediaAsset {
            id: Uuid::new_v4(),
            name: "locked.mp4".into(),
            path: PathBuf::from("locked.mp4"),
            kind: MediaKind::Video,
            duration_us: secs_to_us(2.0),
            width: 1280,
            height: 720,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            modified_at_secs: None,
        };
        let aid = a.id;
        app.project.assets.push(a);
        let c3 = add_media_clip_to_track(&mut app.project, v1, aid, secs_to_us(2.0)).unwrap();
        app.project.tracks[v1].locked = true;

        let origins = vec![
            (c1, secs_to_us(1.0)),
            (c2, secs_to_us(3.0)),
            (c3, secs_to_us(2.0)),
        ];

        // Moving left by -5s clamps to -1s (min unlocked origin) so relative spacing is preserved
        app.move_clip_group(&origins, -secs_to_us(5.0));
        assert_eq!(app.project.find_clip(c1).unwrap().1.timeline_start_us, 0);
        assert_eq!(
            app.project.find_clip(c2).unwrap().1.timeline_start_us,
            secs_to_us(2.0)
        );
        // Locked track clip stays untouched
        assert_eq!(
            app.project.find_clip(c3).unwrap().1.timeline_start_us,
            secs_to_us(2.0)
        );
    }

    #[test]
    fn test_app_preferences_defaults_and_serde_roundtrip() {
        let tmp_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/yuicut_test_prefs");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let prefs_file = tmp_dir.join("yuicut_prefs.json");

        // Backward-compat: empty JSON falls back to English default
        let from_empty: persistence::AppPreferences = serde_json::from_str("{}").unwrap();
        assert_eq!(from_empty.language, crate::i18n::Language::En);
        assert_eq!(from_empty.default_preview_max_width, 0);
        assert_eq!(from_empty.autosave_interval_secs, AUTOSAVE_INTERVAL_SECS);
        assert!(from_empty.recent_projects.is_empty());
        assert!(from_empty.use_proxies);
        assert!(!from_empty.auto_proxy_over_1080p);
        assert!(from_empty.whisper_cli_path.is_none());
        assert!(from_empty.whisper_model_path.is_none());
        assert_eq!(from_empty.whisper_language, "auto");

        // Save and load roundtrip
        let custom = persistence::AppPreferences {
            language: crate::i18n::Language::Es,
            default_preview_max_width: 640,
            autosave_interval_secs: 120,
            recent_projects: vec![PathBuf::from("proj_a.yuicut.json")],
            use_proxies: false,
            auto_proxy_over_1080p: true,
            whisper_cli_path: Some(PathBuf::from("E:/bin/whisper-cli.exe")),
            whisper_model_path: Some(PathBuf::from("E:/models/ggml-base.bin")),
            whisper_language: "es".to_string(),
        };
        assert!(custom.save_to(&prefs_file));
        let loaded = persistence::AppPreferences::load_from(&prefs_file);
        assert_eq!(loaded, custom);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_recent_projects_dedup_and_limit_10() {
        let mut prefs = persistence::AppPreferences::default();
        for i in 0..12 {
            prefs.record_recent_project(std::path::Path::new(&format!("p{i}.yuicut.json")));
        }
        assert_eq!(prefs.recent_projects.len(), persistence::MAX_RECENT_PROJECTS);
        assert_eq!(prefs.recent_projects[0], PathBuf::from("p11.yuicut.json"));
        assert_eq!(prefs.recent_projects[9], PathBuf::from("p2.yuicut.json"));

        // Re-recording an existing entry moves it to index 0 without duplicating
        prefs.record_recent_project(std::path::Path::new("p5.yuicut.json"));
        assert_eq!(prefs.recent_projects.len(), persistence::MAX_RECENT_PROJECTS);
        assert_eq!(prefs.recent_projects[0], PathBuf::from("p5.yuicut.json"));
        assert_eq!(
            prefs
                .recent_projects
                .iter()
                .filter(|p| *p == std::path::Path::new("p5.yuicut.json"))
                .count(),
            1
        );

        prefs.clear_recent_projects();
        assert!(prefs.recent_projects.is_empty());
    }

    #[test]
    fn test_close_gaps_does_not_shift_text_track_clips() {
        let ctx = egui::Context::default();
        let mut app = YuiCutApp::new_for_test(ctx);
        app.auto_close_gaps = true;
        let text_ti = app.project.first_track_index(TrackKind::Text).unwrap();
        let clip_id = yuicut_core::add_text_clip_to_track(
            &mut app.project,
            text_ti,
            "Title",
            TextStyle::title_center("Hola"),
            secs_to_us(10.0),
            secs_to_us(4.0),
        )
        .unwrap();
        app.playhead_us = secs_to_us(12.0);
        yuicut_core::trim_clip_right(&mut app.project, clip_id, secs_to_us(12.0)).unwrap();

        app.close_gaps_and_focus_playhead(text_ti);

        let (_, clip) = app.project.find_clip(clip_id).unwrap();
        assert_eq!(clip.timeline_start_us, secs_to_us(10.0));
        assert_eq!(clip.duration_us, secs_to_us(2.0));
        assert_eq!(app.playhead_us, secs_to_us(12.0));
    }

    #[test]
    fn test_copy_paste_clips_via_egui_events() {
        let ctx = egui::Context::default();
        let mut app = YuiCutApp::new_for_test(ctx.clone());
        let text_ti = app.project.first_track_index(TrackKind::Text).unwrap();
        let clip_id = yuicut_core::add_text_clip_to_track(
            &mut app.project,
            text_ti,
            "Title",
            TextStyle::title_center("Hola"),
            secs_to_us(2.0),
            secs_to_us(3.0),
        )
        .unwrap();
        app.project.tracks[text_ti].clips[0].transition_in = Some(yuicut_core::ClipTransition {
            kind: yuicut_core::TransitionKind::Crossfade,
            duration_us: 500_000,
        });
        app.select_single_clip(clip_id);

        // Simulate egui-winit emitting Event::Copy (without Event::Key(Key::C))
        let mut copy_input = egui::RawInput::default();
        copy_input.events.push(egui::Event::Copy);
        let copy_out = ctx.run(copy_input, |ctx| {
            let has_copy = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
            assert!(has_copy);
            app.copy_selected_clips();
        });
        assert_eq!(app.clipboard_clips.len(), 1);
        assert!(copy_out.platform_output.commands.iter().any(|cmd| matches!(
            cmd,
            egui::OutputCommand::CopyText(s) if s == "yuicut:clips:1"
        )));

        // Simulate egui-winit emitting Event::Paste at playhead 8s (without Event::Key(Key::V))
        app.playhead_us = secs_to_us(8.0);
        let mut paste_input = egui::RawInput::default();
        paste_input
            .events
            .push(egui::Event::Paste("yuicut:clips:1".into()));
        let _ = ctx.run(paste_input, |ctx| {
            let has_paste =
                ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))));
            assert!(has_paste);
            app.paste_clipboard_clips();
        });

        assert_eq!(app.project.tracks[text_ti].clips.len(), 2);
        let pasted = &app.project.tracks[text_ti].clips[1];
        assert_ne!(pasted.id, clip_id);
        assert_eq!(pasted.timeline_start_us, secs_to_us(8.0));
        assert_eq!(pasted.duration_us, secs_to_us(3.0));
        assert_eq!(pasted.transition_in, None);
    }
}
