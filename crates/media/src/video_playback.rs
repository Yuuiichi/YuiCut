use crate::backend::RgbaFrame;
use crate::ffmpeg_cli::hidden_command;
use crossbeam_channel::{Receiver, SendTimeoutError, Sender};
use std::io::Read;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use uuid::Uuid;
use yuicut_core::{us_to_secs, MediaAsset, TimeUs};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoStreamKey {
    pub clip_id: Uuid,
    pub asset_id: Uuid,
    pub max_width: u32,
    pub speed_milli: u32,
    pub color_key: (i16, i16, i16),
}

#[derive(Debug, Clone)]
pub struct StreamedVideoFrame {
    pub timeline_us: TimeUs,
    pub frame: RgbaFrame,
}

/// Streams continuous native-FPS video frames from FFmpeg over a bounded raw RGBA pipe
/// for smooth real-time playback (e.g. 60 FPS).
pub struct VideoPlaybackStream {
    active_key: Option<VideoStreamKey>,
    active_fps: f64,
    stop_flag: Option<Arc<AtomicBool>>,
    ready_flag: Option<Arc<AtomicBool>>,
    child_handle: Option<Arc<Mutex<Option<Child>>>>,
    frame_rx: Option<Receiver<StreamedVideoFrame>>,
    recycle_tx: Option<Sender<Vec<u8>>>,
    next_frame: Option<StreamedVideoFrame>,
    worker: Option<JoinHandle<()>>,
}

impl Default for VideoPlaybackStream {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoPlaybackStream {
    pub fn new() -> Self {
        Self {
            active_key: None,
            active_fps: 30.0,
            stop_flag: None,
            ready_flag: None,
            child_handle: None,
            frame_rx: None,
            recycle_tx: None,
            next_frame: None,
            worker: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &mut self,
        ffmpeg_path: &Path,
        key: VideoStreamKey,
        asset: &MediaAsset,
        start_timeline_us: TimeUs,
        src_start_us: TimeUs,
        play_dur_us: TimeUs,
        speed: f32,
        color_adjust: yuicut_core::ColorAdjust,
        on_first_frame: impl Fn() + Send + 'static,
    ) {
        self.stop();

        let spd = if speed.is_finite() {
            speed.clamp(0.25, 8.0)
        } else {
            1.0
        };
        let src_w = asset.width.max(2);
        let src_h = asset.height.max(2);
        let original_res = key.max_width == 0 || key.max_width >= src_w;
        let (target_w, target_h) = if original_res {
            (src_w, src_h)
        } else {
            let tw = ((src_w.min(key.max_width.max(64))) / 2 * 2).max(2);
            let aspect = src_h as f64 / src_w as f64;
            let th = (((tw as f64 * aspect).round() as u32) / 2 * 2).max(2);
            (tw, th)
        };

        let target_fps = if asset.fps > 1.0 && asset.fps <= 144.0 {
            asset.fps
        } else {
            30.0
        };

        let src_start_s = us_to_secs(src_start_us.max(0));
        let src_dur_s = us_to_secs(play_dur_us.max(16_000)) * spd as f64;

        let mut args: Vec<String> = vec![
            "-hide_banner".into(),
            "-loglevel".into(),
            "error".into(),
            "-ss".into(),
            format!("{src_start_s:.4}"),
            "-t".into(),
            format!("{src_dur_s:.4}"),
            "-i".into(),
            asset.path.to_string_lossy().into_owned(),
            "-an".into(),
        ];
        let mut vf_parts = Vec::new();
        if (spd - 1.0).abs() > 0.01 {
            vf_parts.push(format!("setpts=(PTS-STARTPTS)/{spd:.4}"));
        }
        if !original_res {
            vf_parts.push(format!("scale={target_w}:{target_h}:flags=fast_bilinear"));
        }
        if let Some(eq_filter) = crate::filtergraph::build_color_eq_filter(&color_adjust) {
            vf_parts.push(eq_filter);
        }
        if !vf_parts.is_empty() {
            args.push("-vf".into());
            args.push(vf_parts.join(","));
        }
        args.extend([
            "-r".into(),
            format!("{target_fps:.3}"),
            "-pix_fmt".into(),
            "rgba".into(),
            "-f".into(),
            "rawvideo".into(),
            "pipe:1".into(),
        ]);

        let stop = Arc::new(AtomicBool::new(false));
        let ready = Arc::new(AtomicBool::new(false));
        let child_slot: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
        let (frame_tx, frame_rx) = crossbeam_channel::bounded::<StreamedVideoFrame>(4);
        let (recycle_tx, recycle_rx) = crossbeam_channel::bounded::<Vec<u8>>(6);

        let ffmpeg = ffmpeg_path.to_path_buf();
        let stop_c = Arc::clone(&stop);
        let ready_c = Arc::clone(&ready);
        let child_c = Arc::clone(&child_slot);

        let handle = thread::spawn(move || {
            run_video_stream(
                &ffmpeg,
                &args,
                target_w,
                target_h,
                target_fps,
                start_timeline_us,
                stop_c,
                ready_c,
                child_c,
                frame_tx,
                recycle_rx,
                on_first_frame,
            );
        });

        self.active_key = Some(key);
        self.active_fps = target_fps;
        self.stop_flag = Some(stop);
        self.ready_flag = Some(ready);
        self.child_handle = Some(child_slot);
        self.frame_rx = Some(frame_rx);
        self.recycle_tx = Some(recycle_tx);
        self.next_frame = None;
        self.worker = Some(handle);
    }

    pub fn recycle_buffer(&self, buf: Vec<u8>) {
        if let Some(tx) = &self.recycle_tx {
            let _ = tx.try_send(buf);
        }
    }

    /// Returns the most recent streamed frame whose timestamp is `<= playhead_us`,
    /// skipping overdue frames cleanly to stay in sync with audio.
    pub fn poll_frame_at(&mut self, playhead_us: TimeUs) -> Option<RgbaFrame> {
        let mut latest_due: Option<RgbaFrame> = None;

        loop {
            if self.next_frame.is_none() {
                let rx = self.frame_rx.as_ref()?;
                match rx.try_recv() {
                    Ok(frame) => self.next_frame = Some(frame),
                    Err(_) => break,
                }
            }

            let is_due = self
                .next_frame
                .as_ref()
                .is_some_and(|f| f.timeline_us <= playhead_us);
            if is_due {
                if let Some(f) = self.next_frame.take() {
                    if let Some(prev) = latest_due.replace(f.frame) {
                        self.recycle_buffer(prev.data);
                    }
                }
            } else {
                break;
            }
        }

        latest_due
    }

    pub fn active_key(&self) -> Option<VideoStreamKey> {
        self.active_key
    }

    pub fn active_fps(&self) -> f64 {
        self.active_fps
    }

    pub fn is_ready(&self) -> bool {
        self.ready_flag
            .as_ref()
            .map(|f| f.load(Ordering::Acquire))
            .unwrap_or(true)
    }

    pub fn stop(&mut self) {
        self.active_key = None;
        self.frame_rx = None;
        self.recycle_tx = None;
        self.next_frame = None;
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(slot) = self.child_handle.take() {
            if let Ok(mut guard) = slot.lock() {
                if let Some(mut child) = guard.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
        }
        self.ready_flag = None;
        let _ = self.worker.take();
    }
}

impl Drop for VideoPlaybackStream {
    fn drop(&mut self) {
        self.frame_rx = None;
        self.recycle_tx = None;
        self.next_frame = None;
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(slot) = self.child_handle.take() {
            if let Ok(mut guard) = slot.lock() {
                if let Some(mut child) = guard.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_video_stream(
    ffmpeg: &Path,
    args: &[String],
    width: u32,
    height: u32,
    fps: f64,
    start_timeline_us: TimeUs,
    stop: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
    child_slot: Arc<Mutex<Option<Child>>>,
    frame_tx: Sender<StreamedVideoFrame>,
    recycle_rx: Receiver<Vec<u8>>,
    on_first_frame: impl Fn(),
) {
    let mut child = match hidden_command(ffmpeg)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => {
            ready.store(true, Ordering::Release);
            return;
        }
    };

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        ready.store(true, Ordering::Release);
        return;
    };

    if let Ok(mut guard) = child_slot.lock() {
        *guard = Some(child);
    }

    let frame_bytes = (width * height * 4) as usize;
    let mut frame_idx: u64 = 0;

    while !stop.load(Ordering::Acquire) {
        let mut buf = recycle_rx
            .try_recv()
            .ok()
            .filter(|b| b.len() == frame_bytes)
            .unwrap_or_else(|| vec![0u8; frame_bytes]);
        let mut filled = 0usize;
        while filled < frame_bytes && !stop.load(Ordering::Acquire) {
            match stdout.read(&mut buf[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }

        if filled < frame_bytes || stop.load(Ordering::Acquire) {
            break;
        }

        let timeline_us =
            start_timeline_us + ((frame_idx as f64 / fps) * 1_000_000.0).round() as TimeUs;
        let mut msg = StreamedVideoFrame {
            timeline_us,
            frame: RgbaFrame {
                width,
                height,
                data: buf,
            },
        };

        let mut sent = false;
        while !stop.load(Ordering::Acquire) {
            match frame_tx.send_timeout(msg, Duration::from_millis(10)) {
                Ok(()) => {
                    sent = true;
                    break;
                }
                Err(SendTimeoutError::Timeout(returned)) => {
                    msg = returned;
                }
                Err(SendTimeoutError::Disconnected(_)) => break,
            }
        }
        if !sent {
            break;
        }

        if frame_idx == 0 {
            ready.store(true, Ordering::Release);
            on_first_frame();
        }
        frame_idx += 1;
    }

    ready.store(true, Ordering::Release);
    if let Ok(mut guard) = child_slot.lock() {
        if let Some(mut c) = guard.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
