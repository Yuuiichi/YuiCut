pub mod analysis;
pub mod audio_playback;
pub mod backend;
pub mod ffmpeg_cli;
pub mod filtergraph;
pub mod video_playback;

pub use analysis::{extract_audio_waveform, filmstrip_timestamps};
pub use audio_playback::AudioPlayer;
pub use backend::*;
pub use ffmpeg_cli::FfmpegCliBackend;
pub use filtergraph::{
    build_atempo_chain, build_audio_preview_command_args, build_compress_file_command_args,
    build_export_command_args, compute_target_size_plan, detected_cpu_threads, DetectedGpuCodec,
    ExportCodec, ExportSettings, TargetSizePlan,
};
pub use video_playback::{StreamedVideoFrame, VideoPlaybackStream, VideoStreamKey};
