pub mod analysis;
pub mod audio_playback;
pub mod backend;
pub mod ffmpeg_cli;
pub mod filtergraph;
pub mod video_playback;
pub mod whisper;

pub use analysis::{extract_audio_waveform, filmstrip_timestamps};
pub use audio_playback::{linear_peak_to_vu, AudioPlayer};
pub use backend::*;
pub use ffmpeg_cli::{generate_video_proxy, FfmpegCliBackend};
pub use filtergraph::{
    build_atempo_chain, build_audio_preview_command_args, build_blur_filter, build_color_eq_filter,
    build_compress_file_command_args, build_export_command_args, build_snapshot_command_args,
    compute_target_size_plan, detected_cpu_threads, DetectedGpuCodec, ExportCodec, ExportFormat,
    ExportSettings, TargetSizePlan,
};
pub use video_playback::{StreamedVideoFrame, VideoPlaybackStream, VideoStreamKey};
pub use whisper::{
    build_whisper_args, discover_whisper_cli, extract_audio_16k_wav, run_whisper_to_srt,
    WhisperConfig,
};
