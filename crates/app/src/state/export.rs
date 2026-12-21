use super::*;
use std::path::Path;
use yuicut_media::ExportSettings;

fn strip_file_extension(label: &str) -> String {
    let trimmed = label.trim();
    Path::new(trimmed)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(trimmed)
        .to_string()
}

impl YuiCutApp {
    pub fn is_export_running(&self) -> bool {
        matches!(self.export_modal.state, ExportState::Running { .. }) || self.export_rx.is_some()
    }

    pub fn cancel_export(&mut self) {
        if let Some(handle) = &self.export_cancel {
            handle.cancel();
        }
    }

    fn missing_assets_in_project(&self, project: &Project) -> Vec<MediaAsset> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for track in &project.tracks {
            if track.hidden {
                continue;
            }
            for clip in &track.clips {
                if let Some(id) = clip.asset_id() {
                    if self.missing_asset_ids.contains(&id) && seen.insert(id) {
                        if let Some(asset) = project.find_asset(id) {
                            out.push(asset.clone());
                        }
                    }
                }
            }
        }
        out
    }

    pub fn open_export_modal_for_clip(&mut self, clip_id: Uuid) {
        if self.is_export_running() {
            self.export_modal.open = true;
            return;
        }
        let Some((_, clip)) = self.project.find_clip(clip_id) else {
            return;
        };
        let label = clip.label.clone();
        let clip_asset_dir = clip
            .asset_id()
            .and_then(|id| self.project.find_asset(id))
            .and_then(|a| a.path.parent())
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf);

        self.stop_playback();
        self.sync_project_specs_from_timeline();
        self.select_single_clip(clip_id);

        self.export_modal.open = true;
        let stem = strip_file_extension(&label);
        self.export_modal.video_title = if stem.is_empty() {
            self.project.name.clone()
        } else {
            stem
        };
        if self.export_modal.output_dir.trim().is_empty() {
            let fallback_dir = clip_asset_dir.or_else(|| {
                self.project
                    .assets
                    .first()
                    .and_then(|a| a.path.parent())
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(Path::to_path_buf)
            });
            if let Some(dir) = fallback_dir {
                self.export_modal.output_dir = dir.to_string_lossy().into_owned();
            }
        }
        self.export_modal.width = self.project.width;
        self.export_modal.height = self.project.height;
        self.export_modal.fps = self.project.fps;
        self.export_modal.scope = ExportScope::SelectedClip {
            clip_id,
            isolated: false,
        };
        if !matches!(self.export_modal.state, ExportState::Running { .. }) {
            self.export_modal.state = ExportState::Idle;
            if !self.export_modal.user_selected_cpu {
                if let Some(best_gpu) = self.available_gpu_codecs.first() {
                    self.export_modal.codec = best_gpu.codec;
                }
            }
        }
    }

    pub fn start_export(&mut self) {
        self.finish_startup_probe_blocking();
        let t = self.t();
        if !self.ffmpeg_ready {
            self.export_modal.state = ExportState::Error(t.export_err_no_ffmpeg.into());
            return;
        }
        let scope = self.export_modal.scope;
        let project_clone = match scope {
            ExportScope::FullTimeline => self.project.clone(),
            ExportScope::InOutRange => self
                .project
                .resolved_export_range()
                .map(|(rin, rout)| self.project.sliced_for_range(rin, rout))
                .unwrap_or_else(|| self.project.clone()),
            ExportScope::SelectedClip { clip_id, isolated } => {
                let Some((_, clip)) = self.project.find_clip(clip_id) else {
                    self.export_modal.state =
                        ExportState::Error(t.export_err_clip_not_found.into());
                    return;
                };
                let (clip_start, clip_end) = (clip.timeline_start_us, clip.timeline_end_us());
                if isolated {
                    let Some(iso) = yuicut_core::project_isolated_clip(&self.project, clip_id)
                    else {
                        self.export_modal.state =
                            ExportState::Error(t.export_err_clip_not_found.into());
                        return;
                    };
                    iso
                } else {
                    self.project.sliced_for_range(clip_start, clip_end)
                }
            }
        };
        if project_clone.total_duration_us() <= 0 {
            let msg = if matches!(scope, ExportScope::FullTimeline) {
                t.export_err_empty_timeline
            } else {
                t.export_err_empty_range
            };
            self.export_modal.state = ExportState::Error(msg.into());
            return;
        }
        self.refresh_missing_assets();
        let missing = self.missing_assets_in_project(&project_clone);
        if !missing.is_empty() {
            let names: Vec<String> = missing.iter().take(5).map(|a| a.name.clone()).collect();
            let extra = missing.len().saturating_sub(5);
            self.export_modal.state = ExportState::Error(t.fmt_missing_export_error(
                missing.len(),
                &names.join(", "),
                extra,
            ));
            return;
        }
        if self.export_modal.video_title.trim().is_empty() {
            self.export_modal.state = ExportState::Error(t.export_err_no_title.into());
            return;
        }
        if self.export_modal.output_dir.trim().is_empty() {
            self.export_modal.state = ExportState::Error(t.export_err_no_dir.into());
            return;
        }
        let Some(out_path) = self.export_modal.resolved_output_path() else {
            self.export_modal.state = ExportState::Error(t.export_err_invalid_path.into());
            return;
        };
        let is_audio_only = self.export_modal.format.is_audio_only();
        if !is_audio_only
            && !self.export_modal.codec.is_gpu()
            && self.available_gpu_codecs.is_empty()
            && !self.export_modal.user_selected_cpu
        {
            self.export_modal.state = ExportState::GpuUnavailableAskCpu {
                reason: t.export_err_no_gpu.into(),
            };
            return;
        }
        if let Some(parent) = out_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        self.export_modal.active_export_path = Some(out_path.clone());

        let settings = ExportSettings {
            output_path: out_path.clone(),
            width: self.export_modal.width,
            height: self.export_modal.height,
            fps: self.export_modal.fps,
            codec: self.export_modal.codec,
            format: self.export_modal.format,
            crf: self.export_modal.crf,
            target_size_mb: if !is_audio_only && self.export_modal.discord_compress_20mb {
                Some(20.0)
            } else {
                None
            },
        };
        let backend = Arc::clone(&self.backend);

        let (tx, rx) = crossbeam_channel::unbounded();
        let cancel_handle = ExportCancelHandle::new();
        let thread_cancel = cancel_handle.clone();
        self.export_rx = Some(rx);
        self.export_cancel = Some(cancel_handle);
        self.export_modal.state = ExportState::Running {
            progress: ExportProgress {
                fraction: 0.0,
                current_us: 0,
                total_us: project_clone.total_duration_us(),
                status: t.export_status_preparing.into(),
            },
        };

        let export_ctx = self.egui_ctx.clone();
        let done_label = t.export_done_title;
        thread::spawn(move || {
            let tx_prog = tx.clone();
            let prog_ctx = export_ctx.clone();
            let result = backend.export_project(
                &project_clone,
                &settings,
                thread_cancel,
                Box::new(move |prog| {
                    let _ = tx_prog.send(Ok(prog));
                    prog_ctx.request_repaint();
                }),
            );
            match result {
                Ok(()) => {
                    let _ = tx.send(Ok(ExportProgress {
                        fraction: 1.0,
                        current_us: project_clone.total_duration_us(),
                        total_us: project_clone.total_duration_us(),
                        status: format!("{done_label}: {}", out_path.display()),
                    }));
                }
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                }
            }
            export_ctx.request_repaint();
        });
    }

    pub fn confirm_export_with_cpu(&mut self) {
        self.export_modal.codec = ExportCodec::H264Cpu;
        self.export_modal.user_selected_cpu = true;
        self.start_export();
    }

    pub fn export_snapshot_to(&mut self, output_path: PathBuf) -> Result<(), String> {
        self.finish_startup_probe_blocking();
        if !self.ffmpeg_ready {
            return Err(self.t().export_err_no_ffmpeg.into());
        }
        self.backend
            .export_snapshot(&self.project, self.playhead_us, &output_path)
            .map_err(|e| e.to_string())
    }
}

#[cfg(windows)]
pub(super) fn play_export_complete_sound() {
    use std::ffi::c_void;
    use std::ptr;

    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_ALIAS: u32 = 0x0001_0000;
    const MB_ICONASTERISK: u32 = 0x0000_0040;

    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundW(psz_sound: *const u16, hmod: *mut c_void, fdw_sound: u32) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn MessageBeep(u_type: u32) -> i32;
    }

    let play_alias = |alias: &str| -> bool {
        let wide: Vec<u16> = alias.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            PlaySoundW(
                wide.as_ptr(),
                ptr::null_mut(),
                SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
            ) != 0
        }
    };

    // Windows 10/11 default notification chime ("Windows Notify System Generic.wav"),
    // falling back to SystemNotification ("Windows Background.wav") and MessageBeep.
    if !play_alias("Notification.Default") && !play_alias("SystemNotification") {
        unsafe {
            MessageBeep(MB_ICONASTERISK);
        }
    }
}

#[cfg(not(windows))]
pub(super) fn play_export_complete_sound() {}
