use crate::ffmpeg_cli::hidden_command;
use crate::filtergraph::build_audio_preview_command_args;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
#[cfg(windows)]
use std::time::Duration;
use yuicut_core::{Project, TimeUs};

/// Scales signed 16-bit little-endian PCM samples in-place by `gain`.
fn apply_pcm_gain(buf: &mut [u8], gain: f32) {
    if (gain - 1.0).abs() <= 0.001 {
        return;
    }
    if gain <= 0.0005 {
        buf.fill(0);
        return;
    }
    for chunk in buf.as_chunks_mut::<2>().0 {
        let sample = i16::from_le_bytes(*chunk) as f32;
        let scaled = (sample * gain).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        *chunk = scaled.to_le_bytes();
    }
}

/// Computes peak left/right levels in `0.0..=1.0` from stereo signed 16-bit little-endian PCM.
fn compute_stereo_peaks(buf: &[u8]) -> (f32, f32) {
    let mut max_l: u32 = 0;
    let mut max_r: u32 = 0;
    for frame in buf.as_chunks::<4>().0 {
        let l = i16::from_le_bytes([frame[0], frame[1]]).unsigned_abs() as u32;
        let r = i16::from_le_bytes([frame[2], frame[3]]).unsigned_abs() as u32;
        if l > max_l {
            max_l = l;
        }
        if r > max_r {
            max_r = r;
        }
    }
    (
        (max_l as f32 / 32768.0).min(1.0),
        (max_r as f32 / 32768.0).min(1.0),
    )
}

/// Converts a linear peak amplitude (`0.0..=1.0`) to a logarithmic dBFS VU ratio
/// (`0.0..=1.0`) mapped from `-48.0 dB` (`0.0`) to `0.0 dB` (`1.0`).
pub fn linear_peak_to_vu(peak: f32) -> f32 {
    if !peak.is_finite() || peak <= 1e-4 {
        0.0
    } else {
        ((20.0 * peak.log10() + 48.0) / 48.0).clamp(0.0, 1.0)
    }
}

/// Streams real-time timeline audio decoded by FFmpeg to the system audio output.
pub struct AudioPlayer {
    stop_flag: Option<Arc<AtomicBool>>,
    ready_flag: Option<Arc<AtomicBool>>,
    volume_bits: Arc<AtomicU32>,
    peak_l_bits: Arc<AtomicU32>,
    peak_r_bits: Arc<AtomicU32>,
    child_handle: Option<Arc<Mutex<Option<Child>>>>,
    worker: Option<JoinHandle<()>>,
}

impl Default for AudioPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioPlayer {
    pub fn new() -> Self {
        Self {
            stop_flag: None,
            ready_flag: None,
            volume_bits: Arc::new(AtomicU32::new(1.0_f32.to_bits())),
            peak_l_bits: Arc::new(AtomicU32::new(0.0_f32.to_bits())),
            peak_r_bits: Arc::new(AtomicU32::new(0.0_f32.to_bits())),
            child_handle: None,
            worker: None,
        }
    }

    /// Returns the latest post-gain stereo peak levels `(left, right)` in `0.0..=1.0`.
    pub fn levels(&self) -> (f32, f32) {
        (
            f32::from_bits(self.peak_l_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0),
            f32::from_bits(self.peak_r_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0),
        )
    }

    /// Updates real-time playback monitoring gain without restarting FFmpeg.
    pub fn set_volume(&self, volume: f32) {
        self.volume_bits
            .store(volume.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
    }

    /// Starts streaming mixed timeline audio starting from `start_us`.
    pub fn start(
        &mut self,
        ffmpeg_path: &Path,
        project: &Project,
        start_us: TimeUs,
        on_ready: impl Fn() + Send + 'static,
    ) {
        self.stop();

        let Some(args) = build_audio_preview_command_args(project, start_us) else {
            let ready = Arc::new(AtomicBool::new(true));
            self.ready_flag = Some(ready);
            on_ready();
            return;
        };

        let stop = Arc::new(AtomicBool::new(false));
        let ready = Arc::new(AtomicBool::new(false));
        let child_slot: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));

        let ffmpeg = ffmpeg_path.to_path_buf();
        let stop_c = Arc::clone(&stop);
        let ready_c = Arc::clone(&ready);
        let vol_c = Arc::clone(&self.volume_bits);
        let peak_l_c = Arc::clone(&self.peak_l_bits);
        let peak_r_c = Arc::clone(&self.peak_r_bits);
        let child_c = Arc::clone(&child_slot);

        let handle = thread::spawn(move || {
            run_audio_stream(
                &ffmpeg,
                &args,
                stop_c,
                ready_c,
                vol_c,
                peak_l_c,
                peak_r_c,
                child_c,
                on_ready,
            );
        });

        self.stop_flag = Some(stop);
        self.ready_flag = Some(ready);
        self.child_handle = Some(child_slot);
        self.worker = Some(handle);
    }

    /// Stops playback immediately without blocking the UI thread.
    pub fn stop(&mut self) {
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        if let Some(slot) = self.child_handle.take() {
            if let Ok(mut guard) = slot.try_lock() {
                if let Some(child) = guard.as_mut() {
                    let _ = child.kill();
                }
            }
        }
        self.peak_l_bits
            .store(0.0_f32.to_bits(), Ordering::Relaxed);
        self.peak_r_bits
            .store(0.0_f32.to_bits(), Ordering::Relaxed);
        self.ready_flag = None;
        // Detach worker so UI never stalls waiting for OS audio teardown or child reaping.
        let _ = self.worker.take();
    }

    /// Returns `true` when audio output has received its first PCM chunk (or when
    /// no audio is needed / playback failed), keeping the playhead synced with audio.
    pub fn is_ready(&self) -> bool {
        self.ready_flag
            .as_ref()
            .map(|f| f.load(Ordering::Acquire))
            .unwrap_or(true)
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
mod winmm_sys {
    use std::ffi::c_void;

    #[allow(clippy::upper_case_acronyms)]
    pub type HWAVEOUT = *mut c_void;
    #[allow(clippy::upper_case_acronyms)]
    pub type MMRESULT = u32;

    pub const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
    pub const WAVE_FORMAT_PCM: u16 = 1;
    pub const CALLBACK_NULL: u32 = 0;
    pub const WHDR_DONE: u32 = 0x0000_0001;
    pub const MMSYSERR_NOERROR: u32 = 0;

    #[repr(C, packed)]
    pub struct WaveFormatEx {
        pub w_format_tag: u16,
        pub n_channels: u16,
        pub n_samples_per_sec: u32,
        pub n_avg_bytes_per_sec: u32,
        pub n_block_align: u16,
        pub w_bits_per_sample: u16,
        pub cb_size: u16,
    }

    #[repr(C)]
    pub struct WaveHdr {
        pub lp_data: *mut u8,
        pub dw_buffer_length: u32,
        pub dw_bytes_recorded: u32,
        pub dw_user: usize,
        pub dw_flags: u32,
        pub dw_loops: u32,
        pub lp_next: *mut WaveHdr,
        pub reserved: usize,
    }

    #[link(name = "winmm")]
    extern "system" {
        pub fn waveOutOpen(
            phwo: *mut HWAVEOUT,
            u_device_id: u32,
            pwfx: *const WaveFormatEx,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> MMRESULT;
        pub fn waveOutClose(hwo: HWAVEOUT) -> MMRESULT;
        pub fn waveOutPrepareHeader(hwo: HWAVEOUT, pwh: *mut WaveHdr, cbwh: u32) -> MMRESULT;
        pub fn waveOutUnprepareHeader(hwo: HWAVEOUT, pwh: *mut WaveHdr, cbwh: u32) -> MMRESULT;
        pub fn waveOutWrite(hwo: HWAVEOUT, pwh: *mut WaveHdr, cbwh: u32) -> MMRESULT;
        pub fn waveOutReset(hwo: HWAVEOUT) -> MMRESULT;
    }
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn run_audio_stream(
    ffmpeg: &Path,
    args: &[String],
    stop: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
    volume_bits: Arc<AtomicU32>,
    peak_l_bits: Arc<AtomicU32>,
    peak_r_bits: Arc<AtomicU32>,
    child_slot: Arc<Mutex<Option<Child>>>,
    on_ready: impl Fn() + Send + 'static,
) {
    use std::ptr;
    use winmm_sys::*;

    // 48 kHz * 2 channels * 2 bytes = 192,000 bytes/sec -> 3,840 bytes = 20 ms per chunk
    const CHUNK_BYTES: usize = 3840;
    const NUM_BUFFERS: usize = 4;
    let mut notified = false;

    if stop.load(Ordering::Relaxed) {
        ready.store(true, Ordering::Release);
        on_ready();
        return;
    }

    let mut child = match hidden_command(ffmpeg)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => {
            ready.store(true, Ordering::Release);
            on_ready();
            return;
        }
    };

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        ready.store(true, Ordering::Release);
        on_ready();
        return;
    };

    if let Ok(mut guard) = child_slot.lock() {
        *guard = Some(child);
    }

    if stop.load(Ordering::Relaxed) {
        ready.store(true, Ordering::Release);
        on_ready();
        cleanup_child(&child_slot);
        return;
    }

    let wfx = WaveFormatEx {
        w_format_tag: WAVE_FORMAT_PCM,
        n_channels: 2,
        n_samples_per_sec: 48_000,
        n_avg_bytes_per_sec: 192_000,
        n_block_align: 4,
        w_bits_per_sample: 16,
        cb_size: 0,
    };

    let mut hwo: HWAVEOUT = ptr::null_mut();
    let open_res = unsafe {
        waveOutOpen(
            &mut hwo,
            WAVE_MAPPER,
            &wfx,
            0,
            0,
            CALLBACK_NULL,
        )
    };
    if open_res != MMSYSERR_NOERROR || hwo.is_null() {
        ready.store(true, Ordering::Release);
        on_ready();
        cleanup_child(&child_slot);
        return;
    }

    struct Slot {
        data: Vec<u8>,
        hdr: Box<WaveHdr>,
        prepared: bool,
        in_flight: bool,
    }

    let mut slots: Vec<Slot> = (0..NUM_BUFFERS)
        .map(|_| {
            let mut data = vec![0u8; CHUNK_BYTES];
            let lp_data = data.as_mut_ptr();
            let hdr = Box::new(WaveHdr {
                lp_data,
                dw_buffer_length: CHUNK_BYTES as u32,
                dw_bytes_recorded: 0,
                dw_user: 0,
                dw_flags: 0,
                dw_loops: 0,
                lp_next: ptr::null_mut(),
                reserved: 0,
            });
            Slot {
                data,
                hdr,
                prepared: false,
                in_flight: false,
            }
        })
        .collect();

    let hdr_size = std::mem::size_of::<WaveHdr>() as u32;
    let mut read_buf = vec![0u8; CHUNK_BYTES];

    loop {
        if stop.load(Ordering::Acquire) {
            break;
        }

        // Read a full 4-byte-aligned PCM chunk (or until EOF)
        let mut filled = 0usize;
        while filled < CHUNK_BYTES && !stop.load(Ordering::Acquire) {
            match stdout.read(&mut read_buf[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        // Align to stereo 16-bit frame boundary (4 bytes)
        filled &= !3;
        if filled == 0 || stop.load(Ordering::Acquire) {
            break;
        }
        let gain = f32::from_bits(volume_bits.load(Ordering::Relaxed));
        apply_pcm_gain(&mut read_buf[..filled], gain);
        let (pl, pr) = compute_stereo_peaks(&read_buf[..filled]);
        peak_l_bits.store(pl.to_bits(), Ordering::Relaxed);
        peak_r_bits.store(pr.to_bits(), Ordering::Relaxed);

        // Wait for a free / WHDR_DONE buffer slot
        let slot_idx = loop {
            if stop.load(Ordering::Acquire) {
                break None;
            }
            let mut found = None;
            for (i, s) in slots.iter_mut().enumerate() {
                if !s.in_flight {
                    found = Some(i);
                    break;
                }
                let flags = unsafe { ptr::read_volatile(&s.hdr.dw_flags) };
                if (flags & WHDR_DONE) != 0 {
                    s.in_flight = false;
                    found = Some(i);
                    break;
                }
            }
            if let Some(i) = found {
                break Some(i);
            }
            thread::sleep(Duration::from_millis(4));
        };

        let Some(i) = slot_idx else {
            break;
        };

        let slot = &mut slots[i];
        if slot.prepared {
            unsafe {
                waveOutUnprepareHeader(hwo, slot.hdr.as_mut(), hdr_size);
            }
            slot.prepared = false;
        }

        slot.data[..filled].copy_from_slice(&read_buf[..filled]);
        slot.hdr.lp_data = slot.data.as_mut_ptr();
        slot.hdr.dw_buffer_length = filled as u32;
        slot.hdr.dw_flags = 0;

        let prep = unsafe { waveOutPrepareHeader(hwo, slot.hdr.as_mut(), hdr_size) };
        if prep != MMSYSERR_NOERROR {
            continue;
        }
        slot.prepared = true;

        let write_res = unsafe { waveOutWrite(hwo, slot.hdr.as_mut(), hdr_size) };
        if write_res == MMSYSERR_NOERROR {
            slot.in_flight = true;
            ready.store(true, Ordering::Release);
            if !notified {
                notified = true;
                on_ready();
            }
        }
    }

    ready.store(true, Ordering::Release);
    if !notified {
        on_ready();
    }

    // If playback ended naturally, wait briefly for remaining queued audio to finish
    if !stop.load(Ordering::Acquire) {
        while !stop.load(Ordering::Acquire) {
            let mut any_pending = false;
            for s in &mut slots {
                if s.in_flight {
                    let flags = unsafe { ptr::read_volatile(&s.hdr.dw_flags) };
                    if (flags & WHDR_DONE) != 0 {
                        s.in_flight = false;
                    } else {
                        any_pending = true;
                    }
                }
            }
            if !any_pending {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    unsafe {
        waveOutReset(hwo);
        for s in &mut slots {
            if s.prepared {
                waveOutUnprepareHeader(hwo, s.hdr.as_mut(), hdr_size);
                s.prepared = false;
            }
        }
        waveOutClose(hwo);
    }

    peak_l_bits.store(0.0_f32.to_bits(), Ordering::Relaxed);
    peak_r_bits.store(0.0_f32.to_bits(), Ordering::Relaxed);
    cleanup_child(&child_slot);
}

#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)]
fn run_audio_stream(
    ffmpeg: &Path,
    args: &[String],
    stop: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
    volume_bits: Arc<AtomicU32>,
    peak_l_bits: Arc<AtomicU32>,
    peak_r_bits: Arc<AtomicU32>,
    child_slot: Arc<Mutex<Option<Child>>>,
    on_ready: impl Fn() + Send + 'static,
) {
    use std::io::Write;
    use std::process::Command;

    let mut notified = false;
    if stop.load(Ordering::Relaxed) {
        ready.store(true, Ordering::Release);
        on_ready();
        return;
    }

    let mut child = match hidden_command(ffmpeg)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => {
            ready.store(true, Ordering::Release);
            on_ready();
            return;
        }
    };

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        ready.store(true, Ordering::Release);
        on_ready();
        return;
    };

    if let Ok(mut guard) = child_slot.lock() {
        *guard = Some(child);
    }

    if stop.load(Ordering::Relaxed) {
        ready.store(true, Ordering::Release);
        on_ready();
        cleanup_child(&child_slot);
        return;
    }

    let mut sink = Command::new("paplay")
        .args([
            "--raw",
            "--rate=48000",
            "--format=s16le",
            "--channels=2",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .or_else(|_| {
            Command::new("aplay")
                .args(["-q", "-f", "S16_LE", "-r", "48000", "-c", "2", "-t", "raw"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        })
        .ok();

    let mut buf = [0u8; 3840];
    while !stop.load(Ordering::Acquire) {
        match stdout.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let gain = f32::from_bits(volume_bits.load(Ordering::Relaxed));
                apply_pcm_gain(&mut buf[..n], gain);
                let (pl, pr) = compute_stereo_peaks(&buf[..n & !3]);
                peak_l_bits.store(pl.to_bits(), Ordering::Relaxed);
                peak_r_bits.store(pr.to_bits(), Ordering::Relaxed);
                if let Some(ref mut s) = sink {
                    if let Some(ref mut stdin) = s.stdin {
                        if stdin.write_all(&buf[..n]).is_err() {
                            break;
                        }
                    }
                }
                ready.store(true, Ordering::Release);
                if !notified {
                    notified = true;
                    on_ready();
                }
            }
        }
    }

    ready.store(true, Ordering::Release);
    if !notified {
        on_ready();
    }
    if let Some(mut s) = sink {
        let _ = s.kill();
        let _ = s.wait();
    }
    peak_l_bits.store(0.0_f32.to_bits(), Ordering::Relaxed);
    peak_r_bits.store(0.0_f32.to_bits(), Ordering::Relaxed);
    cleanup_child(&child_slot);
}

fn cleanup_child(child_slot: &Arc<Mutex<Option<Child>>>) {
    if let Ok(mut guard) = child_slot.lock() {
        if let Some(mut c) = guard.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_stereo_peaks() {
        // Silence
        assert_eq!(compute_stereo_peaks(&[0u8; 8]), (0.0, 0.0));

        // Frame 0: L = +16384 (0.5), R = -8192 (0.25)
        // Frame 1: L = -32768 (1.0), R = +24576 (0.75)
        let mut buf = Vec::new();
        buf.extend_from_slice(&16384_i16.to_le_bytes());
        buf.extend_from_slice(&(-8192_i16).to_le_bytes());
        buf.extend_from_slice(&i16::MIN.to_le_bytes());
        buf.extend_from_slice(&24576_i16.to_le_bytes());

        let (pl, pr) = compute_stereo_peaks(&buf);
        assert!((pl - 1.0).abs() < 1e-4);
        assert!((pr - 0.75).abs() < 1e-4);
    }

    #[test]
    fn test_linear_peak_to_vu_dbfs_scale() {
        assert_eq!(linear_peak_to_vu(0.0), 0.0);
        assert_eq!(linear_peak_to_vu(1e-4), 0.0);
        assert_eq!(linear_peak_to_vu(-0.5), 0.0);
        assert_eq!(linear_peak_to_vu(f32::NAN), 0.0);

        assert!((linear_peak_to_vu(1.0) - 1.0).abs() < 1e-4);
        assert!((linear_peak_to_vu(0.5) - 0.875).abs() < 1e-3);
        assert!((linear_peak_to_vu(0.25) - 0.75).abs() < 1e-3);
        assert!((linear_peak_to_vu(0.01) - (1.0 / 6.0)).abs() < 1e-3);

        let floor_48db = 10.0_f32.powf(-48.0 / 20.0);
        assert!(linear_peak_to_vu(floor_48db).abs() < 1e-4);
    }
}
