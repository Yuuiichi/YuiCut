use super::*;
use yuicut_media::ExportSettings;

impl YuiCutApp {
    pub fn is_export_running(&self) -> bool {
        matches!(self.export_modal.state, ExportState::Running { .. }) || self.export_rx.is_some()
    }

    pub fn cancel_export(&mut self) {
        if let Some(handle) = &self.export_cancel {
            handle.cancel();
        }
    }

    pub fn start_export(&mut self) {
        let t = self.t();
        if !self.ffmpeg_ready {
            self.export_modal.state = ExportState::Error(t.export_err_no_ffmpeg.into());
            return;
        }
        if self.project.total_duration_us() <= 0 {
            self.export_modal.state = ExportState::Error(t.export_err_empty_timeline.into());
            return;
        }
        self.refresh_missing_assets();
        let missing = self.missing_timeline_assets();
        if !missing.is_empty() {
            let names: Vec<String> = missing.iter().take(5).map(|a| a.name.clone()).collect();
            let extra = missing.len().saturating_sub(5);
            self.export_modal.state =
                ExportState::Error(t.fmt_missing_export_error(missing.len(), &names.join(", "), extra));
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
        if !self.export_modal.codec.is_gpu()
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
            crf: self.export_modal.crf,
            target_size_mb: if self.export_modal.discord_compress_20mb {
                Some(20.0)
            } else {
                None
            },
        };
        let project_clone = if self.export_modal.export_range_only {
            if let Some((rin, rout)) = self.project.resolved_export_range() {
                self.project.sliced_for_range(rin, rout)
            } else {
                self.project.clone()
            }
        } else {
            self.project.clone()
        };
        if project_clone.total_duration_us() <= 0 {
            self.export_modal.state = ExportState::Error(t.export_err_empty_range.into());
            return;
        }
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
                        status: format!("Completado: {}", out_path.display()),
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
