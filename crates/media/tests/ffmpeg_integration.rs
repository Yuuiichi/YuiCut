use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::AtomicI64;
use std::sync::Arc;
use yuicut_core::*;
use yuicut_media::{
    build_audio_preview_command_args, extract_audio_waveform, ExportSettings, FfmpegCliBackend,
    MediaBackend, VideoPlaybackStream, VideoStreamKey,
};

#[test]
fn test_end_to_end_probe_decode_join_fade_text_export() {
    let backend = FfmpegCliBackend::discover();
    assert!(
        backend.is_available(),
        "FFmpeg must be available at ./bin/ffmpeg.exe or PATH"
    );

    let tmp_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/yuicut_e2e_test");
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let sample_in = tmp_dir.join("sample_src.mp4");
    let sample_out = tmp_dir.join("exported_mvp.mp4");

    // Generate a 3-second synthetic test clip (video + audio) via FFmpeg
    let status = Command::new(&backend.ffmpeg_path)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=30:duration=3",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=3",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&sample_in)
        .status()
        .expect("Failed to generate sample video");
    assert!(status.success(), "Failed to create synthetic sample video");

    // 1. Probe asset
    let asset = backend.probe_asset(&sample_in).expect("probe_asset failed");
    assert_eq!(asset.width, 640);
    assert_eq!(asset.height, 360);
    assert!(asset.has_video);
    assert!(asset.has_audio);
    assert!(asset.duration_us >= secs_to_us(2.8));

    // 2. Decode preview frame
    let frame = backend
        .decode_frame(&asset, secs_to_us(1.0), 320)
        .expect("decode_frame failed");
    assert_eq!(frame.width, 320);
    assert_eq!(frame.height, 180);
    assert_eq!(frame.data.len(), (320 * 180 * 4) as usize);

    // 3. Build project: join 2 clips, split first clip, apply Fade-in & Fade-out, add Text
    let mut project = Project::new_default("E2E_Test");
    project.width = 640;
    project.height = 360;
    project.fps = 30.0;
    let asset_id = asset.id;
    project.assets.push(asset);

    let v1 = project.first_track_index(TrackKind::Video).unwrap();
    let c1 = append_media_clip(&mut project, v1, asset_id).unwrap();
    let c2 = append_media_clip(&mut project, v1, asset_id).unwrap();

    // Cut c1 at 1.5s and remove the second half (testing split + delete)
    let (left_id, right_id) = split_clip_at(&mut project, c1, secs_to_us(1.5)).unwrap();
    delete_clip(&mut project, right_id).unwrap();

    // Move c2 right after left_id (joining the cut clip with c2)
    move_clip(&mut project, c2, v1, secs_to_us(1.5)).unwrap();
    trim_clip_right(&mut project, c2, secs_to_us(3.5)).unwrap();

    // Apply Fade-in on first clip and Fade-out on second clip
    project.find_clip_mut(left_id).unwrap().1.fade_in_us = secs_to_us(0.5);
    project.find_clip_mut(c2).unwrap().1.fade_out_us = secs_to_us(0.5);

    // Add a Text overlay with Fade-in & Fade-out
    let t1 = project.first_track_index(TrackKind::Text).unwrap();
    let txt_id = add_text_clip_to_track(
        &mut project,
        t1,
        "Titulo E2E",
        TextStyle::title_center("YuiCut Beta"),
        secs_to_us(0.5),
        secs_to_us(2.5),
    )
    .unwrap();
    project.find_clip_mut(txt_id).unwrap().1.fade_in_us = secs_to_us(0.4);
    project.find_clip_mut(txt_id).unwrap().1.fade_out_us = secs_to_us(0.4);

    // 4. Export project to MP4
    let settings = ExportSettings::from_project(&project, PathBuf::from(&sample_out), false);
    backend
        .export_project(
            &project,
            &settings,
            yuicut_media::ExportCancelHandle::new(),
            Box::new(|_| {}),
        )
        .expect("export_project failed");

    // 5. Verify exported MP4 via ffprobe
    let exported = backend
        .probe_asset(&sample_out)
        .expect("Failed to probe exported MP4");
    assert_eq!(exported.width, 640);
    assert_eq!(exported.height, 360);
    assert!(exported.has_video);
    assert!(exported.has_audio);
    assert!(
        exported.duration_us >= secs_to_us(3.3) && exported.duration_us <= secs_to_us(3.8),
        "Unexpected exported duration: {} us",
        exported.duration_us
    );

    // Cleanup temp test files
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_export_discord_target_size_limit() {
    let backend = FfmpegCliBackend::discover();
    assert!(
        backend.is_available(),
        "FFmpeg must be available at ./bin/ffmpeg.exe or PATH"
    );

    let tmp_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/yuicut_e2e_discord_test");
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let sample_in = tmp_dir.join("sample_hd.mp4");
    let sample_out = tmp_dir.join("exported_capped.mp4");

    // Generate a 5-second 1280x720 synthetic test clip (video + audio)
    let status = Command::new(&backend.ffmpeg_path)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1280x720:rate=30:duration=5",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=5",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&sample_in)
        .status()
        .expect("Failed to generate 720p sample video");
    assert!(status.success(), "Failed to create synthetic 720p sample");

    let asset = backend.probe_asset(&sample_in).expect("probe_asset failed");
    let mut project = Project::new_default("Discord_Size_Test");
    project.width = 1280;
    project.height = 720;
    project.fps = 30.0;
    let asset_id = asset.id;
    project.assets.push(asset);

    let v1 = project.first_track_index(TrackKind::Video).unwrap();
    append_media_clip(&mut project, v1, asset_id).unwrap();

    // 1. Export with 20 MB cap on a small 5s clip -> should NOT compress, keeps full 1280x720
    let mut settings_under = ExportSettings::from_project(&project, sample_out.clone(), false);
    settings_under.target_size_mb = Some(20.0);

    backend
        .export_project(
            &project,
            &settings_under,
            yuicut_media::ExportCancelHandle::new(),
            Box::new(|_| {}),
        )
        .expect("under-cap export failed");

    let exported_under = backend
        .probe_asset(&sample_out)
        .expect("Failed to probe MP4");
    assert!(exported_under.has_video);
    assert!(exported_under.has_audio);
    assert_eq!(exported_under.width, 1280);
    assert_eq!(exported_under.height, 720);
    let normal_bytes = std::fs::metadata(&sample_out)
        .expect("Exported file missing")
        .len();
    assert!(normal_bytes <= 20_000_000);

    // 2. Export with a tight cap below normal size -> triggers Pass 2 automatic compression
    let compressed_out = tmp_dir.join("exported_compressed.mp4");
    let tight_cap_mb = ((normal_bytes as f64 / 1_000_000.0) * 0.45).max(0.25);
    let mut settings_over = ExportSettings::from_project(&project, compressed_out.clone(), false);
    settings_over.target_size_mb = Some(tight_cap_mb);

    backend
        .export_project(
            &project,
            &settings_over,
            yuicut_media::ExportCancelHandle::new(),
            Box::new(|_| {}),
        )
        .expect("conditional compression export failed");

    let exported_comp = backend
        .probe_asset(&compressed_out)
        .expect("Failed to probe compressed MP4");
    assert!(exported_comp.has_video);
    assert!(exported_comp.has_audio);

    let comp_bytes = std::fs::metadata(&compressed_out)
        .expect("Compressed file missing")
        .len();
    assert!(
        comp_bytes < normal_bytes,
        "Expected conditional compression to shrink file ({comp_bytes} < {normal_bytes})"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_audio_preview_stream_outputs_pcm() {
    let backend = FfmpegCliBackend::discover();
    assert!(
        backend.is_available(),
        "FFmpeg must be available at ./bin/ffmpeg.exe or PATH"
    );

    let tmp_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/yuicut_e2e_audio_test");
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let sample_in = tmp_dir.join("sample_audio.mp4");

    let status = Command::new(&backend.ffmpeg_path)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=30:duration=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&sample_in)
        .status()
        .expect("Failed to create synthetic sample with audio");
    assert!(status.success());

    let asset = backend.probe_asset(&sample_in).expect("probe_asset failed");
    assert!(asset.has_audio);

    let mut project = Project::new_default("Audio_E2E");
    let asset_id = asset.id;
    project.assets.push(asset);
    let v1 = project.first_track_index(TrackKind::Video).unwrap();
    append_media_clip(&mut project, v1, asset_id).unwrap();

    let args = build_audio_preview_command_args(&project, secs_to_us(0.5))
        .expect("audio preview args should exist");
    let out = Command::new(&backend.ffmpeg_path)
        .args(&args)
        .output()
        .expect("failed to execute ffmpeg audio preview");
    assert!(out.status.success(), "ffmpeg audio preview failed");
    assert!(!out.stdout.is_empty(), "PCM stdout should not be empty");
    assert_eq!(out.stdout.len() % 4, 0, "PCM output must be 4-byte aligned");

    // Verify original-resolution decode (max_width == 0)
    let orig_frame = backend
        .decode_frame(&project.assets[0], secs_to_us(0.5), 0)
        .expect("original resolution decode failed");
    assert_eq!(orig_frame.width, project.assets[0].width);
    assert_eq!(orig_frame.height, project.assets[0].height);

    // Verify audio waveform extraction produces normalized peaks with audible energy
    let peaks = extract_audio_waveform(&backend.ffmpeg_path, &project.assets[0])
        .expect("extract_audio_waveform failed");
    assert!(!peaks.is_empty());
    let max_peak = peaks.iter().copied().fold(0.0_f32, f32::max);
    assert!(max_peak > 0.1 && max_peak <= 1.0, "unexpected max peak: {max_peak}");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_video_playback_stream_60fps() {
    let backend = FfmpegCliBackend::discover();
    assert!(
        backend.is_available(),
        "FFmpeg must be available at ./bin/ffmpeg.exe or PATH"
    );

    let tmp_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/yuicut_e2e_60fps_test");
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let sample_in = tmp_dir.join("sample_60fps.mp4");

    let status = Command::new(&backend.ffmpeg_path)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=60:duration=1",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&sample_in)
        .status()
        .expect("Failed to create 60fps sample video");
    assert!(status.success());

    let asset = backend.probe_asset(&sample_in).expect("probe_asset failed");
    assert!(asset.fps >= 59.0, "expected ~60fps asset, got {}", asset.fps);

    let mut stream = VideoPlaybackStream::new();
    let key = VideoStreamKey {
        clip_id: uuid::Uuid::new_v4(),
        asset_id: asset.id,
        max_width: 0,
        speed_milli: 1000,
        color_key: yuicut_core::ColorAdjust::default().cache_key(),
        blur_key: (0, 0),
    };
    stream.start(
        &backend.ffmpeg_path,
        key,
        &asset,
        0,
        0,
        asset.duration_us,
        1.0,
        yuicut_core::ColorAdjust::default(),
        (BlurKind::None, 0.0),
        Arc::new(AtomicI64::new(0)),
        || {},
    );
    assert!(stream.active_fps() >= 59.0);

    // Wait briefly until first frame is ready
    for _ in 0..100 {
        if stream.is_ready() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(stream.is_ready());

    // Poll across 0..1s at ~60fps steps (16.7ms) allowing producer time to push frames
    let mut received = 0usize;
    let step_us = 16_667;
    for i in 0..60 {
        let t = i * step_us;
        for _ in 0..15 {
            if let Some(frame) = stream.poll_frame_at(t) {
                assert_eq!(frame.width, 320);
                assert_eq!(frame.height, 180);
                received += 1;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    stream.stop();
    assert!(
        received >= 20,
        "expected many native 60fps streamed frames, got {received}"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_gpu_encoder_detection_and_export() {
    let backend = FfmpegCliBackend::discover();
    assert!(
        backend.is_available(),
        "FFmpeg must be available at ./bin/ffmpeg.exe or PATH"
    );

    let gpu_codecs = backend.available_gpu_codecs();
    for gpu in &gpu_codecs {
        assert!(gpu.codec.is_gpu(), "expected GPU codec, got {:?}", gpu);
        assert!(
            !gpu.display_label.is_empty(),
            "expected non-empty label for {:?}",
            gpu.codec
        );
    }

    let Some(best_gpu) = gpu_codecs.first() else {
        // No hardware GPU encoder on host; detection cleanly returned empty.
        return;
    };

    let tmp_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/yuicut_e2e_gpu_export_test");
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let sample_in = tmp_dir.join("sample_gpu.mp4");
    let export_out = tmp_dir.join("exported_gpu.mp4");

    let status = Command::new(&backend.ffmpeg_path)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=30:duration=1",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&sample_in)
        .status()
        .expect("Failed to create GPU test sample");
    assert!(status.success());

    let asset = backend.probe_asset(&sample_in).expect("probe_asset failed");
    let mut project = Project::new_default("GPU_E2E");
    let asset_id = asset.id;
    project.assets.push(asset);
    let v1 = project.first_track_index(TrackKind::Video).unwrap();
    append_media_clip(&mut project, v1, asset_id).unwrap();

    let mut settings = ExportSettings::from_project(&project, export_out.clone(), false);
    settings.width = 640;
    settings.height = 360;
    settings.fps = 30.0;
    settings.codec = best_gpu.codec;

    backend
        .export_project(
            &project,
            &settings,
            yuicut_media::ExportCancelHandle::new(),
            Box::new(|_| {}),
        )
        .expect("GPU export_project failed");

    let meta = std::fs::metadata(&export_out).expect("exported GPU MP4 missing");
    assert!(meta.len() > 1_000, "exported GPU MP4 unexpectedly tiny");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_export_cancel_kills_ffmpeg_and_cleans_files() {
    let backend = FfmpegCliBackend::discover();
    assert!(
        backend.is_available(),
        "FFmpeg must be available at ./bin/ffmpeg.exe or PATH"
    );

    let tmp_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/yuicut_e2e_cancel_test");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let sample_in = tmp_dir.join("sample_long.mp4");
    let export_out = tmp_dir.join("cancelled_output.mp4");
    let stale_tmp = tmp_dir.join("cancelled_output.yui_precompress.tmp.mp4");
    std::fs::write(&stale_tmp, b"partial").unwrap();

    // Generate a 10-second 640x360 synthetic clip so export takes noticeable time on CPU
    let status = Command::new(&backend.ffmpeg_path)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=30:duration=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=10",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&sample_in)
        .status()
        .expect("Failed to create synthetic clip for cancel test");
    assert!(status.success());

    let asset = backend.probe_asset(&sample_in).expect("probe_asset failed");
    let mut project = Project::new_default("Cancel_E2E");
    let asset_id = asset.id;
    project.assets.push(asset);
    let v1 = project.first_track_index(TrackKind::Video).unwrap();
    append_media_clip(&mut project, v1, asset_id).unwrap();

    let mut settings = ExportSettings::from_project(&project, export_out.clone(), false);
    settings.width = 1920;
    settings.height = 1080;
    settings.fps = 30.0;
    settings.codec = yuicut_media::ExportCodec::H264Cpu;

    let cancel = yuicut_media::ExportCancelHandle::new();
    let cancel_trigger = cancel.clone();
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let started_tx = std::sync::Mutex::new(Some(started_tx));

    let started = std::time::Instant::now();
    let handle = std::thread::spawn(move || {
        backend.export_project(
            &project,
            &settings,
            cancel,
            Box::new(move |prog| {
                if prog.fraction > 0.01 {
                    if let Some(tx) = started_tx.lock().unwrap().take() {
                        let _ = tx.send(());
                    }
                }
            }),
        )
    });

    // Wait until ffmpeg is actively encoding, then cancel immediately
    let _ = started_rx.recv_timeout(std::time::Duration::from_secs(5));
    cancel_trigger.cancel();

    let res = handle.join().expect("export thread panicked");
    assert!(res.is_err(), "cancelled export must return Err");
    assert!(
        res.unwrap_err()
            .to_string()
            .contains(yuicut_media::EXPORT_CANCELLED_ERR),
        "expected EXPORT_CANCELLED error"
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(8),
        "cancel should terminate promptly"
    );
    assert!(!export_out.exists(), "partial output mp4 must be deleted");
    assert!(!stale_tmp.exists(), "precompress tmp mp4 must be deleted");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
