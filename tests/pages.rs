//! Finds screens of words in songs made here.

use blaze_cdg::{Packet, Song};

const WHITE_ON_BLACK: [u8; 2] = [0, 1];
const SECOND: usize = 300;

/// Builds a song by placing instructions at chosen moments.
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

    /// Draws or XORs 20 solid letters along a row, one packet each.
    fn line(&mut self, at: usize, instruction: u8, row: u8, colors: [u8; 2]) {
        for i in 0..20 {
            let mut data = [30; 16];
            data[..4].copy_from_slice(&[colors[0], colors[1], row, 5 + i]);
            self.put(at + usize::from(i), instruction, &data);
        }
    }

    fn draw(&mut self, at: usize, row: u8) {
        self.line(at, 6, row, WHITE_ON_BLACK);
    }

    /// Turns a line from white to green.
    fn sing(&mut self, at: usize, row: u8) {
        self.line(at, 38, row, [0, 1 ^ 2]);
    }

    fn wipe(&mut self, at: usize, row: u8) {
        self.line(at, 6, row, [0, 0]);
    }

    fn song(self) -> Song {
        Song::from_bytes(self.0.as_flattened())
    }
}

/// The part of the picture that a row of letters fills.
fn row(row: usize) -> std::ops::Range<usize> {
    row * 12..row * 12 + 12
}

#[test]
fn a_line_that_stays_is_new_only_once() {
    let mut song = Maker::new(20);
    song.draw(SECOND, 4);
    song.draw(SECOND + 30, 8);
    song.sing(3 * SECOND, 4);
    // The first line gives way to another while the second is still waiting to be sung.
    song.wipe(5 * SECOND, 4);
    song.draw(5 * SECOND + 30, 4);
    song.sing(7 * SECOND, 8);
    song.sing(9 * SECOND, 4);
    let pages = song.song().pages();

    assert_eq!(pages.len(), 2);
    let new = |page: usize, r: usize| pages[page].is_new(0..300, row(r));
    assert_eq!([new(0, 4), new(0, 8), new(1, 4), new(1, 8)], [true, true, true, false]);
    let sung = |page: usize, r: usize| pages[page].sung_seconds(0..300, row(r));
    assert_eq!([sung(0, 4), sung(1, 4)], [Some(3.0), Some(9.0)]);
    // It wasn't sung until after the first page, and both pages say when.
    assert_eq!([sung(0, 8), sung(1, 8)], [Some(7.0), Some(7.0)]);
}

#[test]
fn each_column_has_its_own_time() {
    let mut song = Maker::new(10);
    song.draw(SECOND, 4);
    song.sing(3 * SECOND, 4);
    let pages = song.song().pages();
    // The letters are solid in the middle four of their six columns, and start at tile 5.
    let column = |x: usize| pages[0].sung_seconds(x..x + 1, row(4));
    assert_eq!(column(30), None);
    assert_eq!(column(31), Some(3.0));
    assert_eq!(column(37), Some(3.0 + 1.0 / 300.0));
}

#[test]
fn what_is_not_there_has_no_answers() {
    let mut song = Maker::new(10);
    song.draw(SECOND, 4);
    let pages = song.song().pages();
    let page = &pages[0];
    assert!(page.is_new(0..300, row(4)));
    assert!(!page.is_new(0..300, row(8)));
    assert_eq!(page.sung_seconds(0..300, row(4)), None, "it was never sung");
    #[allow(clippy::reversed_empty_ranges)]
    for x in [0..0, 9..3, 500..600, usize::MAX..usize::MAX] {
        assert!(!page.is_new(x.clone(), 0..216));
        assert_eq!(page.sung_seconds(x, 0..usize::MAX), None);
    }
}

#[test]
fn empty_and_blank_songs_have_no_pages() {
    assert!(Song::from_bytes(&[]).pages().is_empty());
    assert!(Song::from_bytes(&[0; 24 * 3000]).pages().is_empty());
}

#[test]
fn any_bytes_work() {
    let mut seed = 1u32;
    for _ in 0..20 {
        let mut packets = vec![[0u8; 24]; 5000];
        for packet in &mut packets {
            for symbol in packet.iter_mut() {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *symbol = (seed >> 24) as u8;
            }
            packet[0] = 9;
            packet[1] = [1, 2, 6, 38, 20, 24, 28, 30, 31][usize::from(packet[1]) % 9];
        }
        let song = Song::from_bytes_unrepaired(packets.as_flattened());
        song.lyrics();
        for page in song.pages() {
            page.is_new(0..300, 0..216);
            page.sung_seconds(0..300, 0..216);
        }
    }
}
