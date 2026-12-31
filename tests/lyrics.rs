//! Reads the words in songs made here, in a font that many discs use.

use blaze_cdg::{Lyrics, Packet, Song};

const SECOND: usize = 300;
const LINE_HEIGHT: usize = 14;

/// Each letter's rows of pixels, down to the bottom of the line. Bit 0 is the rightmost pixel.
const FONT: [(char, usize, &[u16]); 11] = [
    ('I', 2, &[3; 14]),
    ('\'', 2, &[3, 3, 3, 3, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    ('i', 2, &[3, 3, 0, 0, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3]),
    ('m', 14, &[0x379E, 0x3FBF, 0x38E3, 0x30C3, 0x30C3, 0x30C3, 0x30C3, 0x30C3, 0x30C3, 0x30C3]),
    ('a', 9, &[0x07C, 0x1FE, 0x186, 0x01E, 0x0FE, 0x1E6, 0x186, 0x18E, 0x1FE, 0x0F3]),
    ('c', 8, &[0x3C, 0x7E, 0xE7, 0xC0, 0xC0, 0xC0, 0xC0, 0xE7, 0x7E, 0x3C]),
    ('o', 9, &[0x07C, 0x0FE, 0x1C7, 0x183, 0x183, 0x183, 0x183, 0x1C7, 0x0FE, 0x07C]),
    ('s', 8, &[0x7C, 0xFE, 0xC3, 0xE0, 0x78, 0x1E, 0x07, 0xC3, 0x7F, 0x3E]),
    ('d', 9, &[3, 3, 3, 3, 0x07B, 0x0FF, 0x1C7, 0x183, 0x183, 0x183, 0x183, 0x1C7, 0x0FF, 0x07B]),
    ('e', 9, &[0x07C, 0x0FE, 0x1C6, 0x183, 0x1FF, 0x1FF, 0x180, 0x1C3, 0x0FE, 0x07C]),
    ('t', 5, &[12, 12, 12, 31, 31, 12, 12, 12, 12, 12, 12, 15, 7]),
];

struct Maker(Vec<Packet>);

impl Maker {
    fn new(seconds: usize) -> Self {
        let mut song = Self(vec![[0; 24]; seconds * SECOND]);
        // Entry 0 is black, 1 is white and 2 is green.
        song.put(0, 30, &[0, 0, 63, 63, 3, 48]);
        song
    }

    fn put(&mut self, at: usize, instruction: u8, data: &[u8]) {
        assert_eq!(self.0[at], [0; 24], "two instructions in one place");
        self.0[at][..2].copy_from_slice(&[9, instruction]);
        self.0[at][4..4 + data.len()].copy_from_slice(data);
    }

    fn clear(&mut self, at: usize) {
        self.put(at, 1, &[0, 0]);
    }

    /// Sends the tiles that a line of words is on, from left to right.
    fn line(&mut self, at: usize, instruction: u8, top: usize, colors: [u8; 2], words: &str) {
        let mut pixels = vec![[false; 300]; 216];
        let mut left = 40;
        for letter in words.chars() {
            let Some((_, width, rows)) = FONT.iter().find(|(other, ..)| *other == letter) else {
                left += 6;
                continue;
            };
            for (i, row) in rows.iter().enumerate() {
                for x in 0..*width {
                    pixels[top + LINE_HEIGHT - rows.len() + i][left + x] = row >> (width - 1 - x) & 1 == 1;
                }
            }
            left += width + 2;
        }
        let mut at = at;
        for column in 0..50 {
            for row in 0..18 {
                let mut data = [0; 16];
                data[..4].copy_from_slice(&[colors[0], colors[1], row as u8, column as u8]);
                for y in 0..12 {
                    let line = &pixels[row * 12 + y][column * 6..][..6];
                    data[4 + y] = line.iter().fold(0, |bits, &pixel| bits << 1 | u8::from(pixel));
                }
                if data[4..] != [0; 12] {
                    self.put(at, instruction, &data);
                    at += 1;
                }
            }
        }
    }

    fn draw(&mut self, at: usize, top: usize, words: &str) {
        self.line(at, 6, top, [0, 1], words);
    }

    fn sing(&mut self, at: usize, top: usize, words: &str) {
        self.line(at, 38, top, [0, 1 ^ 2], words);
    }

    fn song(self) -> Song {
        Song::from_bytes(self.0.as_flattened())
    }
}

fn text(lyrics: &Lyrics) -> Vec<String> {
    lyrics.lines.iter().map(|line| line.text()).collect()
}

#[test]
fn reads_what_is_sung_and_when() {
    let mut song = Maker::new(30);
    song.draw(SECOND, 80, "cosmic cadet"); // the title, which nobody sings
    song.clear(4 * SECOND);
    song.draw(5 * SECOND, 60, "I'm a cosmic cadet");
    song.draw(6 * SECOND, 90, "it's me");
    song.sing(10 * SECOND, 60, "I'm a cosmic cadet");
    song.sing(15 * SECOND, 90, "it's me");
    let lyrics = song.song().lyrics();

    assert_eq!(text(&lyrics), ["I'm a cosmic cadet", "it's me"]);
    assert_eq!(lyrics.share_read, 1.0);
    assert!(lyrics.is_timed);
    for (line, start) in lyrics.lines.iter().zip([10.0, 15.0]) {
        assert!((line.start() - start).abs() < 0.02, "{}", line.start());
    }
    let words = &lyrics.lines[0].words;
    assert!(words.iter().all(|word| word.is_whole() && word.start < word.end));
    assert!(words.windows(2).all(|pair| pair[0].start < pair[1].start));
}

#[test]
fn a_song_without_highlights_still_has_lines() {
    let mut song = Maker::new(10);
    song.draw(SECOND, 60, "it's me");
    let lyrics = song.song().lyrics();
    assert_eq!(text(&lyrics), ["it's me"]);
    assert!(!lyrics.is_timed);
    assert!((1.0..2.0).contains(&lyrics.lines[0].start()));
}

#[test]
fn it_says_when_it_does_not_know_the_font() {
    // The demo song's font isn't from any karaoke disc.
    let lyrics = Song::from_bytes(include_bytes!("../demo/copilot.cdg")).lyrics();
    assert!(lyrics.share_read < 0.1, "{}", lyrics.share_read);
    assert!(Song::from_bytes(&[]).lyrics().lines.is_empty());
}

#[test]
fn the_title_comes_before_the_singing() {
    // The title is small, and the first verse stays longer.
    let mut song = Maker::new(40);
    song.draw(SECOND, 80, "cosmic cadet");
    song.draw(2 * SECOND, 110, "it's me");
    song.clear(6 * SECOND);
    song.draw(7 * SECOND, 60, "I'm a cosmic cadet");
    song.draw(8 * SECOND, 90, "it's a comic to me");
    song.sing(12 * SECOND, 60, "I'm a cosmic cadet");
    song.sing(13 * SECOND, 90, "it's a comic to me");
    let at = song.song().title_seconds();
    assert!((2.0..=6.0).contains(&at), "{at}");

    // Without a title, it's the first screen, before the words change colour.
    let mut song = Maker::new(40);
    song.draw(7 * SECOND, 60, "I'm a cosmic cadet");
    song.draw(8 * SECOND, 90, "it's a comic to me");
    song.sing(12 * SECOND, 60, "I'm a cosmic cadet");
    let at = song.song().title_seconds();
    assert!((8.0..=12.0).contains(&at), "{at}");
}
