//! Repairs a real-looking song, scratched on purpose.

use blaze_cdg::{Parity, Player, Song};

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
    let clean = Song::from_bytes(CLEAN);
    let fixed = Song::from_bytes(SCRATCHED);
    let raw = Song::from_bytes_unrepaired(SCRATCHED);
    let differing = |song: &Song| song.packets().iter().zip(clean.packets()).filter(|(a, b)| a != b).count();
    assert_eq!(differing(&raw), 2_013);
    assert_eq!(differing(&fixed), 95, "only those with more than two bad symbols");
    assert_eq!(fixed.report().repaired, 1_920);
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
