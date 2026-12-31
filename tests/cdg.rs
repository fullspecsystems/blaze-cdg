//! Made-up songs with known pictures. No real song data belongs here.

use blaze_cdg::parity::{encode, repair, Outcome};
use blaze_cdg::{Alpha, Packet, Parity, Player, Song, HEIGHT, RGBA_LEN, WIDTH};

/// A small repeatable random number generator (xorshift).
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % limit
    }
}

fn packet(instruction: u8, data: &[u8]) -> Packet {
    let mut packet = [0; 24];
    packet[0] = 9;
    packet[1] = instruction;
    packet[4..4 + data.len()].copy_from_slice(data);
    encode(&mut packet);
    packet
}

fn clear(color: u8, repeat: u8) -> Packet {
    packet(1, &[color, repeat])
}

/// Palette entry i becomes the grey with level i.
fn greys() -> [Packet; 2] {
    [0u8, 8].map(|first| {
        let data: Vec<u8> = (first..first + 8).flat_map(|i| [i << 2 | i >> 2, (i & 3) << 4 | i]).collect();
        packet(30 + first / 8, &data)
    })
}

/// A solid tile.
fn tile(instruction: u8, color: u8, row: u8, column: u8) -> Packet {
    let mut data = [63; 16];
    data[..4].copy_from_slice(&[0, color, row, column]);
    packet(instruction, &data)
}

fn play(packets: &[Packet]) -> Player {
    let mut player = Player::new(Song::from_bytes(&packets.concat()));
    player.seek(usize::MAX);
    player
}

/// The grey level (0 to 15) at a pixel.
fn level(player: &Player, x: usize, y: usize) -> u8 {
    let mut rgba = vec![0; RGBA_LEN];
    player.screen().render(&mut rgba, Alpha::Opaque);
    rgba[(y * WIDTH + x) * 4] / 17
}

fn with_greys(rest: &[Packet]) -> Vec<Packet> {
    [&greys()[..], rest].concat()
}

/// A long song that uses every instruction.
fn busy_song(packets: usize) -> Vec<Packet> {
    let mut random = Random(203);
    let mut song = with_greys(&[clear(1, 0)]);
    while song.len() < packets {
        let color = random.below(16) as u8;
        let (row, column) = (random.below(18) as u8, random.below(50) as u8);
        song.push(match random.below(200) {
            0 => clear(color, 0),
            1 => packet(2, &[color]),
            2 => packet(20, &[color, 0x20, 0x10]),
            3 => packet(24, &[0, 0x10 | 5, 0x20 | 11]),
            4 => greys()[0],
            5 => packet(28, &[color; 16]),
            6..100 => tile(6, color, row, column),
            _ => tile(38, color, row, column),
        });
    }
    song
}

#[test]
fn parity_matches_a_real_disc() {
    // A filler packet, as found on several commercial discs. It holds no song data.
    let mut real = [0x32; 24];
    real[2..4].copy_from_slice(&[0x0d, 0x0d]);
    real[20..].copy_from_slice(&[0x31, 0x27, 0x37, 0x21]);
    let mut ours = [0x32; 24];
    encode(&mut ours);
    assert_eq!(ours, real);
}

#[test]
fn any_single_bad_symbol_is_repaired() {
    let good = tile(6, 5, 3, 7);
    for place in 0..24 {
        for error in 1..64 {
            let mut bad = good;
            bad[place] ^= error;
            assert_eq!(repair(&mut bad), Outcome::Fixed(1));
            assert_eq!(bad, good);
        }
    }
}

#[test]
fn any_two_bad_symbols_are_repaired() {
    let good = tile(38, 9, 16, 48);
    for first in 0..24 {
        for second in first + 1..24 {
            for errors in 0..63 * 63u16 {
                let mut bad = good;
                bad[first] ^= 1 + (errors / 63) as u8;
                bad[second] ^= 1 + (errors % 63) as u8;
                assert_eq!(repair(&mut bad), Outcome::Fixed(2));
                assert_eq!(bad, good);
            }
        }
    }
}

#[test]
fn draws_clear_border_tile_and_highlight() {
    let player = play(&with_greys(&[clear(3, 0), packet(2, &[7]), tile(6, 5, 2, 4), tile(38, 6, 2, 4)]));
    assert_eq!(level(&player, 0, 0), 7, "border");
    assert_eq!(level(&player, 6, 12), 3, "background");
    assert_eq!(level(&player, 4 * 6, 2 * 12), 5 ^ 6, "highlighted tile");
    assert_eq!(level(&player, 4 * 6 + 5, 2 * 12 + 11), 5 ^ 6, "its last pixel");
    assert_eq!(level(&player, 5 * 6, 2 * 12), 3, "its neighbour");
}

#[test]
fn leftmost_pixel_is_the_high_bit() {
    let mut data = [0; 16];
    data[..5].copy_from_slice(&[1, 2, 1, 1, 0b10_0000]);
    let player = play(&with_greys(&[packet(6, &data)]));
    assert_eq!([6, 7, 11].map(|x| level(&player, x, 12)), [2, 1, 1]);
}

#[test]
fn a_clear_works_without_its_first_copy_and_ignores_later_ones() {
    let missed_first = with_greys(&[clear(1, 0), tile(6, 5, 2, 4), clear(1, 3)]);
    assert_eq!(level(&play(&missed_first), 24, 24), 5, "a copy straight after is the same clear");

    let mut later = with_greys(&[clear(1, 0), tile(6, 5, 2, 4)]);
    later.extend([[0; 24]; 100]);
    later.push(clear(1, 3));
    assert_eq!(level(&play(&later), 24, 24), 1, "but not 100 packets on");
}

#[test]
fn tiles_in_the_border_are_hidden_until_they_scroll_in() {
    let mut song = with_greys(&[clear(1, 0), tile(6, 5, 3, 49)]);
    assert_eq!(level(&play(&song), 299, 36), 1);
    song.push(packet(24, &[0, 0x03, 0]));
    let player = play(&song);
    assert_eq!([290, 291, 293, 294].map(|x| level(&player, x, 36)), [1, 5, 5, 1], "3 pixels in");
    song.push(packet(24, &[0, 0x20, 0]));
    let player = play(&song);
    assert_eq!([287, 288, 293, 294].map(|x| level(&player, x, 36)), [1, 5, 5, 1], "all in");
}

#[test]
fn scrolls_move_one_tile_and_fill_or_wrap() {
    // Tile at row 1, column 1, moved each way, with where it lands.
    for (across, down, x, y) in [(0x10, 0, 12, 12), (0, 0x10, 6, 24)] {
        let there = [tile(6, 5, 1, 1), packet(20, &[2, across, down])];
        let player = play(&with_greys(&there));
        assert_eq!(level(&player, x, y), 5);
        assert_eq!(level(&player, 6, 12), 0);
        let and_back = [&there[..], &[packet(20, &[2, across * 2, down * 2])]].concat();
        assert_eq!(level(&play(&with_greys(&and_back)), 6, 12), 5);
    }
    // Off the left edge, twice, then back: wrapped tiles return and filled ones don't.
    for (instruction, expected) in [(24, 5), (20, 2)] {
        let left = packet(instruction, &[2, 0x20, 0]);
        let right = packet(instruction, &[2, 0x10, 0]);
        let player = play(&with_greys(&[tile(6, 5, 1, 1), left, left, right, right]));
        assert_eq!(level(&player, 6, 12), expected);
    }
}

#[test]
fn transparency_is_optional() {
    let mut levels = [0; 16];
    levels[4] = 63;
    let player = play(&with_greys(&[clear(4, 0), packet(28, &levels)]));
    let mut rgba = vec![0; RGBA_LEN];
    player.screen().render(&mut rgba, Alpha::Opaque);
    assert_eq!(rgba[3], 255);
    player.screen().render(&mut rgba, Alpha::FromDisc);
    assert_eq!(rgba[3], 3);
}

#[test]
fn seeking_matches_playing_straight_through() {
    let song = Song::from_bytes(&busy_song(12_345).concat());
    let mut random = Random(9);
    let mut seeker = Player::new(song.clone());
    for _ in 0..60 {
        let target = random.below(13_000);
        seeker.seek(target);
        let mut straight = Player::new(song.clone());
        for step in (0..target).step_by(2_000) {
            straight.seek(step);
        }
        straight.seek(target);
        assert!(seeker.screen() == straight.screen(), "at packet {target}");
    }
}

#[test]
fn odd_times_are_safe() {
    let mut player = Player::new(Song::from_bytes(&busy_song(4_000).concat()));
    for seconds in [f64::NAN, f64::INFINITY, -1.0, 1e300, 0.0] {
        player.seek_seconds(seconds);
    }
    assert!(!player.seek_seconds(0.0), "nothing changes when standing still");
}

#[test]
fn a_scratched_song_plays_exactly_like_a_clean_one() {
    let clean = busy_song(9_000);
    let mut random = Random(77);
    let mut scratched = clean.clone();
    let mut damaged = 0;
    for packet in scratched.iter_mut().step_by(7) {
        for _ in 0..2 {
            packet[random.below(24)] ^= 1 + random.below(63) as u8;
        }
        damaged += 1;
    }
    let (clean, fixed) = (play(&clean), play(&scratched));
    assert!(clean.screen() == fixed.screen());
    let report = fixed.song().report();
    assert_eq!((report.parity, report.lost), (Parity::Present, 0));
    // Two hits on one symbol can cancel out, so a few may not have been damaged after all.
    assert!((damaged - 10..=damaged).contains(&report.repaired), "{report:?}");

    let unrepaired = Song::from_bytes_unrepaired(&scratched.concat());
    let mut player = Player::new(unrepaired);
    player.seek(usize::MAX);
    assert!(clean.screen() != player.screen(), "the damage was real");
}

#[test]
fn stripped_parity_is_noticed_and_the_song_still_plays() {
    let clean = busy_song(3_000);
    let mut stripped = clean.clone();
    for packet in &mut stripped {
        packet[2..4].fill(0);
        packet[20..].fill(0);
    }
    let player = play(&stripped);
    assert_eq!(player.song().report().parity, Parity::Missing);
    assert!(player.screen() == play(&clean).screen());
}

#[test]
fn high_bits_and_partial_packets_are_ignored() {
    let clean = busy_song(500);
    let mut bytes: Vec<u8> = clean.concat().iter().map(|byte| byte | 0xC0).collect();
    bytes.extend([9, 1, 2]);
    let song = Song::from_bytes(&bytes);
    assert_eq!(song.packets(), &clean[..]);
    assert_eq!(song.to_bytes(), clean.concat());
}

#[test]
fn noise_never_panics() {
    let mut random = Random(1);
    let mut rgba = vec![0; RGBA_LEN];
    for length in [0, 1, 23, 24, 25, 200_000] {
        let mut bytes: Vec<u8> = (0..length).map(|_| random.below(256) as u8).collect();
        // Make every packet graphics, so the noise reaches the drawing code.
        bytes.iter_mut().step_by(24).for_each(|byte| *byte = 9);
        bytes
            .iter_mut()
            .skip(1)
            .step_by(24)
            .for_each(|byte| *byte = [1, 2, 6, 20, 24, 28, 30, 31, 38][random.below(9)]);
        for song in [Song::from_bytes(&bytes), Song::from_bytes_unrepaired(&bytes)] {
            assert!(song.restored(|| false).is_none());
            assert!(song.title_seconds() <= 60.0);
            let mut player = Player::new(song);
            player.seek(usize::MAX);
            player.screen().render(&mut rgba, Alpha::FromDisc);
        }
    }
    assert_eq!(rgba.len(), WIDTH * HEIGHT * 4);
}

/// Packs a song the way the CAVS converter does.
fn to_mcg(song: &[Packet]) -> Vec<u8> {
    let squeeze = |symbols: &[u8]| -> Vec<u8> {
        let pack = |four: &[u8]| four.iter().fold(0u32, |bits, &symbol| bits << 6 | u32::from(symbol));
        symbols.chunks(4).flat_map(|four| pack(four).to_be_bytes()[1..].to_vec()).collect()
    };
    let mut records = Vec::new();
    for (i, packet) in song.iter().enumerate() {
        let data = &packet[4..20];
        let colors = data[1] << 4 | data[0];
        let (kind, mut fields) = match packet[1] {
            1 => (0, vec![colors]),
            2 => (1, vec![data[0]]),
            30 => (2, squeeze(data)),
            31 => (3, squeeze(data)),
            6 => (4, [vec![colors, data[2], data[3]], squeeze(&data[4..])].concat()),
            38 => (5, [vec![colors, data[2], data[3]], squeeze(&data[4..])].concat()),
            20 => (6, data[..6].to_vec()),
            24 => (7, data[..6].to_vec()),
            _ => continue,
        };
        fields.resize(12, 0);
        let count = (records.len() / 16 + 256) as u16;
        records.extend([fields[1], fields[0], fields[3], fields[2], kind ^ 0x7F]);
        records.extend(&fields[4..]);
        records.push(0);
        records.extend(((i / 4) as u16 ^ count).to_le_bytes());
    }
    let size = (records.len() as u32).to_le_bytes();
    [&b"CAVSMC\0\x01\0\0\0\0"[..], &size, &records, b"\0CAVSUSA999999\xff\xff"].concat()
}

#[test]
fn mcg_unpacks_to_the_original_packets() {
    let mut original = busy_song(6_000);
    // The format has no transparency. Swapping it for tiles keeps every sector full, so that each
    // packet lands back exactly where it was.
    for packet in original.iter_mut().filter(|packet| packet[1] == 28) {
        *packet = tile(6, 1, 1, 1);
    }
    let mcg = to_mcg(&original);
    let song = Song::from_bytes(&mcg);
    assert!(song.packets() == original);
    assert_eq!(song.report().parity, Parity::Missing);
    for length in [6, 15, 16, 17, 40, 1_000] {
        Player::new(Song::from_bytes(&mcg[..length]));
    }
}
