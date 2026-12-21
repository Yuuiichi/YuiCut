use anyhow::Result;
use std::path::Path;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use yuicut_core::{MediaAsset, Project, TimeUs};

use crate::filtergraph::{DetectedGpuCodec, ExportSettings};

pub const EXPORT_CANCELLED_ERR: &str = "EXPORT_CANCELLED";

#[derive(Clone, Default)]
pub struct ExportCancelHandle {
    cancelled: Arc<AtomicBool>,
    active_child: Arc<Mutex<Option<Child>>>,
}

impl ExportCancelHandle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Ok(mut guard) = self.active_child.lock() {
            if let Some(child) = guard.as_mut() {
                let _ = child.kill();
            }
        }
    }

    pub fn set_active_child(&self, child: Child) {
        let should_kill = self.is_cancelled();
        if let Ok(mut guard) = self.active_child.lock() {
            *guard = Some(child);
            if should_kill {
                if let Some(c) = guard.as_mut() {
                    let _ = c.kill();
                }
            }
        }
    }

    pub fn take_active_child(&self) -> Option<Child> {
        self.active_child.lock().ok().and_then(|mut g| g.take())
    }
}

#[derive(Debug, Clone)]
pub struct RgbaFrame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct ExportProgress {
    pub fraction: f32,
    pub current_us: TimeUs,
    pub total_us: TimeUs,
    pub status: String,
}

/// Decoupled media backend trait.
/// Phase 1 implements this via `FfmpegCliBackend` (ffprobe/ffmpeg).
/// Phase 2 can swap in `LibavNativeBackend` (`ffmpeg-next` + NVDEC) without touching the UI.
pub trait MediaBackend: Send + Sync {
    fn is_available(&self) -> bool;
    fn supports_nvenc(&self) -> bool;
    fn available_gpu_codecs(&self) -> Vec<DetectedGpuCodec>;
    fn probe_asset(&self, path: &Path) -> Result<MediaAsset>;
    fn decode_frame(&self, asset: &MediaAsset, time_us: TimeUs, max_width: u32) -> Result<RgbaFrame>;
    fn export_project(
        &self,
        project: &Project,
        settings: &ExportSettings,
        cancel: ExportCancelHandle,
        on_progress: Box<dyn Fn(ExportProgress) + Send>,
    ) -> Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_export_cancel_handle_flag() {
        let handle = ExportCancelHandle::new();
        assert!(!handle.is_cancelled());
        let cloned = handle.clone();
        cloned.cancel();
        assert!(handle.is_cancelled());
        assert!(cloned.is_cancelled());
    }
}
