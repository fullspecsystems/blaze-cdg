//! Puts the words of a song together with when they're sung.

use crate::letters::{self, UNREAD};
use crate::Page;

/// A song's lyrics, as [`Song::lyrics`](crate::Song::lyrics) reads them from the picture.
#[derive(Clone, Debug, Default)]
pub struct Lyrics {
    /// The lines in the order they're sung. A chorus that's sung twice is here twice.
    pub lines: Vec<LyricLine>,
    /// How much of the lyrics it could read, from 0 to 1. It's low for a disc in an unusual font,
    /// and then a text reader (OCR) will do better.
    pub share_read: f64,
    /// Whether the words change colour as they're sung. If they don't, the times are when each
    /// screen was finished.
    pub is_timed: bool,
}

/// A line of lyrics.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    /// Never empty.
    pub words: Vec<LyricWord>,
}

/// One word, with its times in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricWord {
    /// Each letter that couldn't be read is a `□`.
    pub text: String,
    /// When to start singing it.
    pub start: f64,
    /// When it has been sung.
    pub end: f64,
}

impl LyricLine {
    /// The whole line, with spaces.
    pub fn text(&self) -> String {
        let words: Vec<&str> = self.words.iter().map(|word| word.text.as_str()).collect();
        words.join(" ")
    }

    /// When to start singing it, in seconds.
    pub fn start(&self) -> f64 {
        self.words.first().map_or(0.0, |word| word.start)
    }

    /// When it has been sung, in seconds.
    pub fn end(&self) -> f64 {
        self.words.last().map_or(0.0, |word| word.end)
    }
}

pub fn read(pages: &[Page]) -> Lyrics {
    let is_timed = pages.iter().any(Page::is_sung);
    let found = letters::read(pages.iter().map(|page| page.screen().color_numbers()));
    let mut lines = Vec::new();
    let (mut read, mut total) = (0.0, 0.0);
    for (page, found) in pages.iter().zip(found) {
        for (x, y) in page.new_tiles(is_timed) {
            let line = found.iter().find(|line| {
                line.words.iter().any(|(_, area)| {
                    // Letters stick out of the line a little, and so do their outlines.
                    (area.left - 6..area.right + 6).contains(&x)
                        && (area.top - 6..area.bottom + 6).contains(&y)
                })
            });
            total += 1.0;
            read += line.map_or(0.0, |line| line.share_read);
        }
        for line in found {
            let parts = line.words.iter().map(|(text, area)| {
                let range = |start: i32, end: i32| start.max(0) as usize..end.max(0) as usize;
                (text, range(area.left, area.right), range(area.top, area.bottom))
            });
            if !parts.clone().any(|(_, x, y)| page.is_new(x, y)) {
                continue;
            }
            let times: Vec<(&String, Option<(f64, f64)>)> =
                parts.map(|(text, x, y)| (text, page.sung_between(x, y))).collect();
            // Titles and credits are never sung.
            let Some(first) = times.iter().find_map(|(_, times)| *times) else {
                if !is_timed {
                    let at = page.seconds();
                    let words = times
                        .into_iter()
                        .map(|(text, _)| LyricWord { text: text.clone(), start: at, end: at })
                        .collect();
                    lines.push(LyricLine { words });
                }
                continue;
            };
            // A word that didn't change colour goes with the one before it.
            let mut last = first.0;
            let words = times
                .into_iter()
                .map(|(text, times)| {
                    let (start, end) = times.unwrap_or((last, last));
                    last = end;
                    LyricWord { text: text.clone(), start, end }
                })
                .collect();
            lines.push(LyricLine { words });
        }
    }
    lines.sort_by(|a: &LyricLine, b| a.start().total_cmp(&b.start()));
    Lyrics { lines, share_read: if total > 0.0 { read / total } else { 0.0 }, is_timed }
}

impl LyricWord {
    /// Whether every letter could be read.
    pub fn is_whole(&self) -> bool {
        !self.text.contains(UNREAD)
    }
}
