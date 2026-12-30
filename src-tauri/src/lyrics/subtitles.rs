//! Bounded plain-text import for local SRT and WebVTT. Never interpret markup.
use super::notes::LRC_LIMIT;
use std::fmt::Write;

const INVALID: &str = "Invalid subtitle file";

fn clock(value: &str) -> Option<u32> {
    let (time, fraction) = value.split_once(['.', ','])?;
    let mut parts = time.rsplit(':');
    let seconds = parts.next()?;
    let minutes = parts.next()?;
    let hours = parts.next().unwrap_or("00");
    if parts.next().is_some()
        || seconds.len() != 2
        || minutes.len() != 2
        || fraction.len() != 3
        || ![hours, minutes, seconds, fraction]
            .iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let h = hours.parse::<u32>().ok()?;
    let m = minutes.parse::<u32>().ok()?;
    let s = seconds.parse::<u32>().ok()?;
    if s >= 60 || m >= 60 {
        return None;
    }
    h.checked_mul(3600000)?
        .checked_add(m * 60000 + s * 1000 + fraction.parse::<u32>().ok()?)
}

fn stamp(ms: u32) -> String {
    format!("{:02}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}

fn caption(raw: &str, start: u32, end: u32) -> String {
    let mut out = String::new();
    let mut rest = raw;
    let mut last = start;
    while let Some((head, tail)) = rest.split_once('<') {
        out.push_str(head);
        let Some((tag, after)) = tail.split_once('>') else {
            out.push('<');
            rest = tail;
            break;
        };
        if let Some(time) = clock(tag).filter(|ms| *ms >= last && *ms < end) {
            last = time;
            let _ = write!(out, "<{}>", stamp(time));
        }
        rest = after;
    }
    out.push_str(rest);
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

pub(super) fn parse(input: &str) -> Option<String> {
    if input.len() > LRC_LIMIT || input.contains('\0') {
        return None;
    }
    let mut rows = input.trim_start_matches('\u{feff}').lines().peekable();
    let mut lrc = String::new();
    let mut count = 0;
    while let Some(first) = rows.next() {
        let first = first.trim();
        if first.is_empty() {
            continue;
        }
        if matches!(
            first.split_whitespace().next(),
            Some("WEBVTT" | "NOTE" | "STYLE" | "REGION")
        ) {
            for row in rows.by_ref() {
                if row.trim().is_empty() {
                    break;
                }
            }
            continue;
        }
        let timing = if first.contains("-->") {
            first
        } else {
            rows.next()?
        };
        let (left, right) = timing.split_once("-->")?;
        let start = clock(left.trim())?;
        let end = clock(right.split_whitespace().next()?)?;
        if end <= start || count >= 20000 {
            return None;
        }
        let mut line = String::new();
        for row in rows.by_ref() {
            let row = row.trim();
            if row.is_empty() {
                break;
            }
            if row.contains("-->") {
                return None;
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(&caption(row, start, end));
        }
        if line.is_empty() {
            continue;
        }
        // Keep a literal leading bracket from being read as another LRC time.
        writeln!(lrc, "[{}] {}", stamp(start), line).ok()?;
        if lrc.len() > LRC_LIMIT {
            return None;
        }
        count += 1;
    }
    (count > 0).then_some(lrc)
}

pub(crate) fn to_lrc(input: &str) -> Result<String, String> {
    parse(input).ok_or_else(|| INVALID.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_only_local_cues_and_preserves_word_times() {
        let lrc=to_lrc("\u{feff}WEBVTT\r\n\r\nNOTE sample\r\nnot a cue\r\n\r\nfirst\r\n00:01.010 --> 00:05.000 align:start\r\n<i>one</i> <00:02.020>two\r\nthree").unwrap();
        let lines = crate::lyrics::notes::validated_lrc(&lrc).unwrap();
        assert_eq!(lines[0].timestamp_ms, 1010);
        assert_eq!(lines[0].text, "one two three");
        assert_eq!(lines[0].words[1].timestamp_ms, 2020);
        assert_eq!(
            to_lrc("1\n01:20:03,200 --> 01:20:05,220\n[00:07] literal").unwrap(),
            "[80:03.200] [00:07] literal\n"
        );
        for bad in [
            "WEBVTT",
            "00:00.000 --> 00:00.000\nx",
            "1\n00:00:75,000 --> 00:00:80,000\nx",
            "999999:00:00.000 --> 999999:00:01.000\nx",
            "00:01.000 --> 00:03.000\nx\0",
        ] {
            assert!(to_lrc(bad).is_err());
        }
    }
}
