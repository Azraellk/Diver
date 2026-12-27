//! Synced lyrics from standard `.lrc` files or lyrics stored in the song's tags.

use lofty::file::TaggedFileExt;
use lofty::tag::ItemKey;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    /// Start time in seconds and text. Times are all zero when not synced.
    pub lines: Vec<(f32, String)>,
    pub synced: bool,
}

impl Lyrics {
    pub fn parse(text: &str) -> Self {
        let mut timed = Vec::new();
        let mut plain = Vec::new();
        let mut offset = 0.0;
        for raw in text.trim_start_matches('\u{feff}').lines() {
            let mut rest = raw.trim();
            let mut times = Vec::new();
            let mut is_info = false;
            while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
                if let Some(t) = parse_time(tag) {
                    times.push(t);
                } else if let Some(ms) = tag.strip_prefix("offset:") {
                    offset = ms.trim().parse::<f32>().unwrap_or(0.0) / 1000.0;
                    is_info = true;
                } else if ["ar", "ti", "al", "by", "au", "length", "re", "ve", "la", "tool"]
                    .iter()
                    .any(|k| tag.strip_prefix(k).is_some_and(|r| r.starts_with(':')))
                {
                    is_info = true;
                } else {
                    break; // Text such as "[Chorus]" belongs to the lyrics.
                }
                rest = after.trim_start();
            }
            if is_info && times.is_empty() {
                continue;
            }
            let line = strip_word_times(rest);
            if times.is_empty() {
                plain.push((0.0, line));
            } else {
                timed.extend(times.into_iter().map(|t| (t, line.clone())));
            }
        }
        if timed.is_empty() {
            let blank = plain.iter().all(|(_, l)| l.is_empty());
            return Lyrics {
                lines: if blank { Vec::new() } else { plain },
                synced: false,
            };
        }
        // A positive offset means the lyrics should appear sooner.
        for (t, _) in &mut timed {
            *t = (*t - offset).max(0.0);
        }
        timed.sort_by(|a, b| a.0.total_cmp(&b.0));
        Lyrics {
            lines: timed,
            synced: true,
        }
    }

    /// The line being sung at a given time.
    pub fn active(&self, seconds: f32) -> Option<usize> {
        if !self.synced {
            return None;
        }
        self.lines
            .partition_point(|(t, _)| *t <= seconds)
            .checked_sub(1)
    }

    pub fn load(song: &Path) -> Self {
        if let Ok(bytes) = std::fs::read(song.with_extension("lrc")) {
            let lyrics = Lyrics::parse(&crate::transfer::decode_text(&bytes));
            if !lyrics.lines.is_empty() {
                return lyrics;
            }
        }
        let Ok(file) = lofty::read_from_path(song) else {
            return Lyrics::default();
        };
        file.tags()
            .iter()
            .flat_map(|t| {
                [ItemKey::Lyrics, ItemKey::UnsyncLyrics]
                    .into_iter()
                    .filter_map(|k| t.get_string(k))
            })
            .map(Lyrics::parse)
            .find(|l| !l.lines.is_empty())
            .unwrap_or_default()
    }
}

/// Parses `mm:ss`, `mm:ss.xx` or `hh:mm:ss.xx`.
fn parse_time(tag: &str) -> Option<f32> {
    let parts: Vec<&str> = tag.trim().split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut total = 0.0;
    for part in parts {
        if !part.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        total = total * 60.0 + part.replace(',', ".").parse::<f32>().ok()?;
    }
    Some(total)
}

fn strip_word_times(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(start) = rest.find('<') {
        let Some(len) = rest[start..].find('>') else {
            break;
        };
        out.push_str(&rest[..start]);
        if parse_time(&rest[start + 1..start + len]).is_none() {
            out.push_str(&rest[start..=start + len]);
        }
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synced_lines_are_sorted_and_found() {
        let l = Lyrics::parse("[ar:Someone]\n[00:10.50]Second\n[00:05.00][00:20.00]Again\n");
        assert!(l.synced);
        let text: Vec<_> = l.lines.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(text, ["Again", "Second", "Again"]);
        assert_eq!(l.active(1.0), None);
        assert_eq!(l.active(5.0), Some(0));
        assert_eq!(l.active(12.0), Some(1));
        assert_eq!(l.active(500.0), Some(2));
    }

    #[test]
    fn offset_and_word_times() {
        let l = Lyrics::parse("[offset:+500]\n[00:02.00]<00:02.00> Hello <00:02.50> there <3>");
        assert_eq!(l.lines, [(1.5, "Hello there <3>".to_string())]);
    }

    #[test]
    fn plain_text_keeps_section_names() {
        let l = Lyrics::parse("[Chorus]\nLa la");
        assert!(!l.synced);
        assert_eq!(l.lines[0].1, "[Chorus]");
        assert_eq!(l.active(9.0), None);
        assert!(Lyrics::parse("\n\n").lines.is_empty());
    }
}
