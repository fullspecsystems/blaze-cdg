//! Finds the title card.

use crate::{pages, Alpha, Command, Packet, Screen, HEIGHT, PACKETS_PER_SECOND, RGBA_LEN, WIDTH};

/// Packets between looks at the screen: half a second.
const STEP: usize = PACKETS_PER_SECOND / 2;
/// Titles come this early, in looks: one minute.
const LOOKS: usize = 120;
/// Less than this much of the screen isn't a title. A single short word fills about 1%.
const SOMETHING: f64 = 0.006;
/// Some titles change colour as they appear. Before this many seconds, that isn't singing.
const INTRO: f64 = 4.0;

/// A moment when the title card is showing.
///
/// The title is the first thing to be drawn and then wiped, so this looks no further than that, or
/// than the first singing. Up to then, it takes the picture that stood still the longest, as the
/// others are half drawn.
pub fn seconds(packets: &[Packet]) -> f64 {
    let packets = &packets[..packets.len().min(LOOKS * STEP)];
    let singing = pages::find(packets)
        .iter()
        .filter_map(|page| page.sung_seconds(0..WIDTH, 0..HEIGHT))
        .filter(|&at| at > INTRO)
        .fold(f64::INFINITY, f64::min);
    let mut screen = Screen::default();
    let (mut now, mut last) = (vec![0; RGBA_LEN], vec![0; RGBA_LEN]);
    let mut fullest = 0.0;
    let mut still = 0;
    let mut best = (0, 0);
    for (look, chunk) in packets.chunks(STEP).enumerate() {
        let end = look * STEP + chunk.len();
        if end as f64 > singing * PACKETS_PER_SECOND as f64 {
            break;
        }
        for (i, packet) in chunk.iter().enumerate() {
            if let Some(command) = Command::parse(packet) {
                screen.apply(look * STEP + i, &command);
            }
        }
        screen.render(&mut now, Alpha::Opaque);
        let filled = filled(&now);
        if fullest > SOMETHING && filled < fullest * 0.35 {
            break;
        }
        fullest = f64::max(fullest, filled);
        still = if now == last { still + 1 } else { 1 };
        if filled > SOMETHING && still >= best.0 {
            best = (still, end);
        }
        std::mem::swap(&mut now, &mut last);
    }
    best.1 as f64 / PACKETS_PER_SECOND as f64
}

/// How much of the picture isn't its commonest colour.
fn filled(rgba: &[u8]) -> f64 {
    let mut counts = [0u32; 4096];
    // Discs have four bits for each colour.
    for pixel in rgba.chunks_exact(4) {
        let color =
            usize::from(pixel[0] >> 4) << 8 | usize::from(pixel[1] & 0xF0) | usize::from(pixel[2] >> 4);
        counts[color] += 1;
    }
    let commonest = counts.iter().max().copied().unwrap_or(0);
    1.0 - f64::from(commonest) / (rgba.len() / 4) as f64
}
