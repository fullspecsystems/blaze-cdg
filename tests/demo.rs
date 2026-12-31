//! Repairs a real-looking song, scratched on purpose.

use blaze_cdg::{Packet, Parity, Player, Song};

const CLEAN: &[u8] = include_bytes!("../demo/copilot.cdg");
const SCRATCHED: &[u8] = include_bytes!("../demo/copilot-scratched.cdg");

#[test]
fn the_clean_song_needs_no_repair() {
    let song = Song::from_bytes(CLEAN);
    let report = song.report();
    assert_eq!(
        (report.parity, report.graphics, report.repaired, report.lost),
        (Parity::Present, 17_833, 0, 0)
    );
    assert_eq!(song.to_bytes(), CLEAN);
}

#[test]
fn scratches_are_repaired_or_dropped() {
    let fixed = Song::from_bytes(SCRATCHED);
    let raw = Song::from_bytes_unrepaired(SCRATCHED);
    assert_eq!(differing(&raw), 2_013);
    assert_eq!(differing(&fixed), 95, "only those with more than two bad symbols");
    assert_eq!(fixed.report().repaired, 1_919);
}

#[test]
fn the_highlights_leave_nothing_behind() {
    let mut player = Player::new(Song::from_bytes(CLEAN));
    // The background is up, and no words are yet.
    player.seek_seconds(63.5);
    let before = player.screen().clone();
    player.seek_seconds(73.0);
    assert!(player.screen() != &before, "words are showing");
    player.seek_seconds(367.0);
    assert!(player.screen() == &before, "every word has gone");
}

/// How many packets differ from the clean song.
fn differing(song: &Song) -> usize {
    let clean = Song::from_bytes(CLEAN);
    assert_eq!(song.packets().len(), clean.packets().len());
    song.packets().iter().zip(clean.packets()).filter(|(a, b)| a != b).count()
}

#[test]
fn restoring_fills_in_what_parity_could_not() {
    let song = Song::from_bytes(SCRATCHED);
    let better = song.restored(|| false).expect("there is something to restore");
    let report = better.report();
    let clean = Song::from_bytes(CLEAN);
    let wrong = better.packets().iter().zip(clean.packets());
    let wrong = wrong.filter(|(a, b)| a != b && **a != [0; 24]).count();
    println!("{report:?}, {} still differ, {wrong} of them wrong", differing(&better));
    assert_eq!(wrong, 0, "anything unsure is left out");
    assert!(differing(&better) < 40);
    assert!(better.restored(|| false).is_none(), "once is enough");
}

#[test]
fn restoring_leaves_a_good_song_alone_and_stops_when_told() {
    assert!(Song::from_bytes(CLEAN).restored(|| false).is_none());
    assert!(Song::from_bytes(SCRATCHED).restored(|| true).is_none());
    assert!(Song::from_bytes_unrepaired(SCRATCHED).restored(|| false).is_none());
}

/// The song as a drive reads it when, at `place`, it carries on `jump` packets from where it was.
/// Each symbol of a packet is read up to seven packets later than the packet starts.
fn with_seam(place: usize, jump: isize) -> Vec<u8> {
    const DELAYS: [usize; 24] = [0, 2, 5, 7, 4, 2, 6, 7, 0, 1, 2, 3, 4, 5, 6, 7, 0, 1, 1, 3, 4, 5, 6, 3];
    let mut read = CLEAN.to_vec();
    for i in 0..read.len() {
        if i / 24 + DELAYS[i % 24] >= place {
            let from = i as isize + jump * 24;
            read[i] = CLEAN.get(from as usize).copied().unwrap_or(0);
        }
    }
    read
}

#[test]
fn a_double_read_is_undone_exactly() {
    // Tiles are being drawn on both sides of this.
    let clean = Song::from_bytes(CLEAN);
    let place = 55_324;
    let song = Song::from_bytes(&with_seam(place, -8));
    let better = song.restored(|| false).expect("the packets at the seam are rejoined");
    // The second copy is blanked, not removed, so that the rest stays on time.
    assert_eq!(better.packets().len(), clean.packets().len());
    assert!(drawn(&better) == drawn(&clean), "every tile is drawn, and drawn once");
    assert_eq!(better.packets()[place + 8..], song.packets()[place + 8..]);
}

/// Every packet that does something, in order.
fn drawn(song: &Song) -> Vec<Packet> {
    song.packets().iter().filter(|packet| packet[0] == 9).copied().collect()
}

#[test]
fn a_skip_is_partly_filled_in() {
    let clean = drawn(&Song::from_bytes(CLEAN));
    let (mut by_parity, mut restored) = (0, 0);
    for place in [19_300, 38_756, 55_324, 77_264] {
        let song = Song::from_bytes(&with_seam(place, 8));
        by_parity += clean.len() - drawn(&song).len();
        if let Some(better) = song.restored(|| false) {
            restored += clean.len() - drawn(&better).len();
        }
    }
    println!("missing: {by_parity} with parity alone, {restored} when restored");
    assert!(restored * 3 < by_parity * 2);
}

#[test]
fn the_title_card_is_found() {
    let song = Song::from_bytes(CLEAN);
    let seconds = song.title_seconds();
    println!("title at {seconds} s");
    let mut player = Player::new(song);
    player.seek_seconds(seconds);
    let title = player.screen().clone();
    player.seek_seconds(seconds - 0.5);
    assert!(player.screen() == &title, "it's standing still");
    assert_eq!(Song::from_bytes(&[]).title_seconds(), 0.0);
}

#[test]
fn pages_have_the_words_and_when_to_sing_them() {
    let pages = Song::from_bytes(CLEAN).pages();
    assert_eq!(pages.len(), 25);
    assert!(pages.windows(2).all(|two| two[0].seconds() < two[1].seconds()));

    let title = &pages[0];
    assert!(title.is_new(0..300, 0..216));
    assert_eq!(title.sung_seconds(0..300, 0..216), None, "nobody sings the title");

    // The first line of the song, as it was timed when the graphics were made.
    let verse = pages[1].sung_seconds(0..300, 0..216).unwrap();
    assert!((verse - 69.22).abs() < 0.05, "{verse}");
    // It's sung from left to right.
    let columns: Vec<f64> = (0..300).filter_map(|x| pages[1].sung_seconds(x..x + 1, 0..216)).collect();
    assert!(columns.first() < columns.last());
}
