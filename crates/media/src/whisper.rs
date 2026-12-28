use crate::backend::ExportCancelHandle;
use anyhow::{anyhow, Context, Result};
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use yuicut_core::TimeUs;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const POLL_INTERVAL: Duration = Duration::from_millis(40);

fn hidden_command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhisperConfig {
    pub cli_path: PathBuf,
    pub model_path: PathBuf,
    pub language: String,
}

fn discover_whisper_cli_in_dir(exe_dir: &Path) -> Option<PathBuf> {
    let bin_dir = exe_dir.join("bin");
    let candidates: [&str; 2] = if cfg!(windows) {
        ["whisper-cli.exe", "main.exe"]
    } else {
        ["whisper-cli", "main"]
    };

    for name in candidates {
        let candidate = bin_dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn discover_whisper_cli() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe_dir = exe.parent()?;
    discover_whisper_cli_in_dir(exe_dir)
}

pub fn build_whisper_args(
    config: &WhisperConfig,
    wav_path: &Path,
    out_prefix: &Path,
) -> Vec<OsString> {
    let lang = config.language.trim();
    let lang = if lang.is_empty() { "auto" } else { lang };

    vec![
        OsString::from("-m"),
        config.model_path.as_os_str().to_os_string(),
        OsString::from("-f"),
        wav_path.as_os_str().to_os_string(),
        OsString::from("-l"),
        OsString::from(lang),
        OsString::from("-osrt"),
        OsString::from("-of"),
        out_prefix.as_os_str().to_os_string(),
    ]
}

fn srt_output_path(out_prefix: &Path) -> PathBuf {
    let mut os = out_prefix.as_os_str().to_os_string();
    os.push(".srt");
    PathBuf::from(os)
}

struct TempFilesGuard {
    paths: Vec<PathBuf>,
}

impl TempFilesGuard {
    fn new(paths: Vec<PathBuf>) -> Self {
        Self { paths }
    }
}

impl Drop for TempFilesGuard {
    fn drop(&mut self) {
        for path in &self.paths {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn spawn_stderr_reader(stderr: Option<std::process::ChildStderr>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut s) = stderr {
            let _ = s.read_to_string(&mut buf);
        }
        buf
    })
}

pub fn extract_audio_16k_wav(
    ffmpeg_path: &Path,
    input_path: &Path,
    source_in_us: TimeUs,
    duration_us: TimeUs,
    out_wav: &Path,
    cancel: &ExportCancelHandle,
) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(anyhow!("Cancelled"));
    }
    if duration_us <= 0 {
        return Err(anyhow!("Audio extraction duration must be positive"));
    }

    if let Some(parent) = out_wav.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).with_context(|| {
            format!(
                "Failed to create directory for WAV output {}",
                parent.display()
            )
        })?;
    }

    let start_s = (source_in_us.max(0) as f64) / 1_000_000.0;
    let dur_s = (duration_us as f64) / 1_000_000.0;

    let mut child = hidden_command(ffmpeg_path)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-ss",
            &format!("{start_s:.4}"),
            "-t",
            &format!("{dur_s:.4}"),
            "-i",
        ])
        .arg(input_path)
        .args([
            "-vn",
            "-sn",
            "-dn",
            "-ar",
            "16000",
            "-ac",
            "1",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(out_wav)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Failed to spawn ffmpeg at {}", ffmpeg_path.display()))?;

    let stderr_handle = spawn_stderr_reader(child.stderr.take());

    let status = loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stderr_handle.join();
            let _ = std::fs::remove_file(out_wav);
            return Err(anyhow!("Cancelled"));
        }

        if let Some(status) = child
            .try_wait()
            .context("Failed while waiting for ffmpeg audio extraction")?
        {
            break status;
        }

        std::thread::sleep(POLL_INTERVAL);
    };

    let stderr_text = stderr_handle.join().unwrap_or_default();
    if !status.success() {
        let _ = std::fs::remove_file(out_wav);
        let msg = stderr_text.trim();
        if msg.is_empty() {
            return Err(anyhow!("FFmpeg audio extraction failed with {status}"));
        }
        return Err(anyhow!("FFmpeg audio extraction failed: {msg}"));
    }

    Ok(())
}

pub fn run_whisper_to_srt(
    config: &WhisperConfig,
    wav_path: &Path,
    out_prefix: &Path,
    cancel: &ExportCancelHandle,
) -> Result<String> {
    let srt_path = srt_output_path(out_prefix);
    let _cleanup = TempFilesGuard::new(vec![wav_path.to_path_buf(), srt_path.clone()]);

    if !config.cli_path.is_file() {
        return Err(anyhow!(
            "Whisper CLI executable not found: {}",
            config.cli_path.display()
        ));
    }
    if !config.model_path.is_file() {
        return Err(anyhow!(
            "Whisper model file not found: {}",
            config.model_path.display()
        ));
    }
    if !wav_path.is_file() {
        return Err(anyhow!(
            "Input WAV file not found: {}",
            wav_path.display()
        ));
    }

    if cancel.is_cancelled() {
        return Err(anyhow!("Cancelled"));
    }

    let args = build_whisper_args(config, wav_path, out_prefix);
    let mut child = hidden_command(&config.cli_path)
        .args(&args)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| {
            format!(
                "Failed to spawn whisper CLI at {}",
                config.cli_path.display()
            )
        })?;

    let stderr_handle = spawn_stderr_reader(child.stderr.take());

    let status = loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stderr_handle.join();
            return Err(anyhow!("Cancelled"));
        }

        if let Some(status) = child
            .try_wait()
            .context("Failed while waiting for whisper CLI")?
        {
            break status;
        }

        std::thread::sleep(POLL_INTERVAL);
    };

    let stderr_text = stderr_handle.join().unwrap_or_default();
    if !status.success() {
        let msg = stderr_text.trim();
        if msg.is_empty() {
            return Err(anyhow!("Whisper CLI failed with {status}"));
        }
        return Err(anyhow!("Whisper CLI failed: {msg}"));
    }

    let srt_content = std::fs::read_to_string(&srt_path).with_context(|| {
        format!(
            "Failed to read whisper SRT output at {}",
            srt_path.display()
        )
    })?;

    Ok(srt_content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(prefix: &str) -> Self {
            let workspace_target = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("target")
                .join(format!("test_{prefix}_{}", Uuid::new_v4()));
            std::fs::create_dir_all(&workspace_target).expect("create test dir under target/");
            Self {
                path: workspace_target,
            }
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn test_build_whisper_args() {
        let wav = Path::new("E:/tmp/audio.wav");
        let out_prefix = Path::new("E:/tmp/out_sub");

        let cfg_explicit = WhisperConfig {
            cli_path: PathBuf::from("E:/bin/whisper-cli.exe"),
            model_path: PathBuf::from("E:/models/ggml-base.bin"),
            language: "es".to_string(),
        };
        let args: Vec<String> = build_whisper_args(&cfg_explicit, wav, out_prefix)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            vec![
                "-m",
                "E:/models/ggml-base.bin",
                "-f",
                "E:/tmp/audio.wav",
                "-l",
                "es",
                "-osrt",
                "-of",
                "E:/tmp/out_sub",
            ]
        );

        let cfg_empty_lang = WhisperConfig {
            cli_path: PathBuf::from("E:/bin/whisper-cli.exe"),
            model_path: PathBuf::from("E:/models/ggml-base.bin"),
            language: "   ".to_string(),
        };
        let args_auto: Vec<String> = build_whisper_args(&cfg_empty_lang, wav, out_prefix)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args_auto[4], "-l");
        assert_eq!(args_auto[5], "auto");
    }

    #[test]
    fn test_run_whisper_validates_missing_paths() {
        let dir = TestDir::new("whisper_validate");
        let existing_cli = dir.path.join("whisper-cli.exe");
        let existing_model = dir.path.join("model.bin");
        let missing_cli = dir.path.join("no-cli.exe");
        let missing_model = dir.path.join("no-model.bin");
        let missing_wav = dir.path.join("no-audio.wav");
        let out_prefix = dir.path.join("out");
        let cancel = ExportCancelHandle::new();

        std::fs::write(&existing_cli, b"stub").expect("write stub cli");
        std::fs::write(&existing_model, b"stub").expect("write stub model");

        // Missing CLI
        let cfg_no_cli = WhisperConfig {
            cli_path: missing_cli,
            model_path: existing_model.clone(),
            language: "en".to_string(),
        };
        let err = run_whisper_to_srt(&cfg_no_cli, &missing_wav, &out_prefix, &cancel).unwrap_err();
        assert!(err.to_string().contains("Whisper CLI executable not found"));

        // Missing model
        let cfg_no_model = WhisperConfig {
            cli_path: existing_cli.clone(),
            model_path: missing_model,
            language: "en".to_string(),
        };
        let err =
            run_whisper_to_srt(&cfg_no_model, &missing_wav, &out_prefix, &cancel).unwrap_err();
        assert!(err.to_string().contains("Whisper model file not found"));

        // Missing WAV
        let cfg_valid_paths = WhisperConfig {
            cli_path: existing_cli,
            model_path: existing_model,
            language: "en".to_string(),
        };
        let err =
            run_whisper_to_srt(&cfg_valid_paths, &missing_wav, &out_prefix, &cancel).unwrap_err();
        assert!(err.to_string().contains("Input WAV file not found"));
    }

    #[test]
    fn test_discover_whisper_cli_in_dir() {
        let dir = TestDir::new("whisper_discover");
        assert!(discover_whisper_cli_in_dir(&dir.path).is_none());

        let bin_dir = dir.path.join("bin");
        std::fs::create_dir_all(&bin_dir).expect("create bin dir");
        assert!(discover_whisper_cli_in_dir(&dir.path).is_none());

        let main_name = if cfg!(windows) { "main.exe" } else { "main" };
        let cli_name = if cfg!(windows) {
            "whisper-cli.exe"
        } else {
            "whisper-cli"
        };

        let main_path = bin_dir.join(main_name);
        std::fs::write(&main_path, b"stub").expect("write main");
        assert_eq!(discover_whisper_cli_in_dir(&dir.path), Some(main_path));

        let cli_path = bin_dir.join(cli_name);
        std::fs::write(&cli_path, b"stub").expect("write whisper-cli");
        assert_eq!(discover_whisper_cli_in_dir(&dir.path), Some(cli_path));
    }
}
