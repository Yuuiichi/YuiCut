use crate::model::TimeUs;
use std::fmt::Write;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SrtCue {
    pub start_us: TimeUs,
    pub end_us: TimeUs,
    pub text: String,
}

fn parse_srt_timestamp(s: &str) -> Option<TimeUs> {
    let mut parts = s.trim().split(':');
    let h_str = parts.next()?;
    let m_str = parts.next()?;
    let sec_ms_str = parts.next()?;
    if parts.next().is_some() {
        return None;
    }

    let (sec_str, ms_str) = sec_ms_str
        .split_once(',')
        .or_else(|| sec_ms_str.split_once('.'))?;

    let h: TimeUs = h_str.parse().ok()?;
    let m: TimeUs = m_str.parse().ok()?;
    let sec: TimeUs = sec_str.parse().ok()?;

    if ms_str.is_empty() || !ms_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let ms_prefix = &ms_str[..ms_str.len().min(3)];
    let mut ms_padded = String::with_capacity(3);
    ms_padded.push_str(ms_prefix);
    while ms_padded.len() < 3 {
        ms_padded.push('0');
    }
    let ms: TimeUs = ms_padded.parse().ok()?;

    if h < 0 || !(0..60).contains(&m) || !(0..60).contains(&sec) || !(0..1000).contains(&ms) {
        return None;
    }

    Some(((h * 3600 + m * 60 + sec) * 1_000 + ms) * 1_000)
}

fn format_srt_timestamp(us: TimeUs) -> String {
    let clamped = us.max(0);
    let total_ms = (clamped + 500) / 1_000;
    let ms = total_ms % 1_000;
    let total_secs = total_ms / 1_000;
    let s = total_secs % 60;
    let total_mins = total_secs / 60;
    let m = total_mins % 60;
    let h = total_mins / 60;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

pub fn parse_srt(input: &str) -> Vec<SrtCue> {
    let stripped = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let normalized = stripped.replace("\r\n", "\n").replace('\r', "\n");

    let mut cues = Vec::new();
    let mut block: Vec<&str> = Vec::new();

    let flush_block = |lines: &mut Vec<&str>, out: &mut Vec<SrtCue>| {
        if lines.is_empty() {
            return;
        }
        if let Some(ts_idx) = lines.iter().position(|line| line.contains("-->")) {
            let ts_line = lines[ts_idx];
            if let Some((left, right)) = ts_line.split_once("-->") {
                let start_token = left.trim();
                let end_token = right.split_whitespace().next().unwrap_or("");
                if let (Some(start_us), Some(end_us)) = (
                    parse_srt_timestamp(start_token),
                    parse_srt_timestamp(end_token),
                ) {
                    if end_us > start_us {
                        let text = lines[ts_idx + 1..].join("\n").trim().to_string();
                        if !text.is_empty() {
                            out.push(SrtCue {
                                start_us,
                                end_us,
                                text,
                            });
                        }
                    }
                }
            }
        }
        lines.clear();
    };

    for line in normalized.split('\n') {
        if line.trim().is_empty() {
            flush_block(&mut block, &mut cues);
        } else {
            block.push(line);
        }
    }
    flush_block(&mut block, &mut cues);

    cues
}

pub fn format_srt(cues: &[SrtCue]) -> String {
    let mut out = String::new();
    let mut index = 1usize;

    for cue in cues {
        let trimmed_text = cue.text.trim();
        if cue.end_us <= cue.start_us || trimmed_text.is_empty() {
            continue;
        }
        let start = format_srt_timestamp(cue.start_us);
        let end = format_srt_timestamp(cue.end_us);
        let _ = write!(out, "{index}\n{start} --> {end}\n{trimmed_text}\n\n");
        index += 1;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_srt_bom_crlf_and_multiline() {
        let input = "\u{FEFF}1\r\n\
00:00:01,500 --> 00:00:03,25\r\n\
Hello world\r\n\
Second line\r\n\
\r\n\
2\r\n\
not a timestamp\r\n\
should be skipped\r\n\
\r\n\
3\r\n\
00:01:02.1234 --> 00:01:05,000 X1:10\r\n\
Trailing cue\r\n";

        let cues = parse_srt(input);
        assert_eq!(
            cues,
            vec![
                SrtCue {
                    start_us: 1_500_000,
                    end_us: 3_250_000,
                    text: "Hello world\nSecond line".to_string(),
                },
                SrtCue {
                    start_us: 62_123_000,
                    end_us: 65_000_000,
                    text: "Trailing cue".to_string(),
                },
            ]
        );
    }

    #[test]
    fn test_format_srt_round_trip() {
        let cues = vec![
            SrtCue {
                start_us: 0,
                end_us: 2_345_000,
                text: "First line\nSecond line".to_string(),
            },
            SrtCue {
                start_us: 3_723_004_000,
                end_us: 3_725_500_000,
                text: "Over an hour".to_string(),
            },
        ];

        let formatted = format_srt(&cues);
        assert_eq!(
            formatted,
            "1\n00:00:00,000 --> 00:00:02,345\nFirst line\nSecond line\n\n\
             2\n01:02:03,004 --> 01:02:05,500\nOver an hour\n\n"
        );

        let reparsed = parse_srt(&formatted);
        assert_eq!(reparsed, cues);
    }
}
