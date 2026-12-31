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
/// Looking for singing is slow, so that's done only as far as the title. If there is some, that was
/// a screen of lyrics, and the title is before it.
pub fn seconds(packets: &[Packet]) -> f64 {
    let packets = &packets[..packets.len().min(LOOKS * STEP)];
    let title = find(packets);
    let singing = pages::find(&packets[..title])
        .iter()
        .filter_map(|page| page.sung_seconds(0..WIDTH, 0..HEIGHT))
        .filter(|&at| at > INTRO)
        .map(|at| (at * PACKETS_PER_SECOND as f64).round() as usize)
        .min();
    let title = match singing {
        Some(singing) if singing < title => find(&packets[..singing / STEP * STEP]),
        _ => title,
    };
    title as f64 / PACKETS_PER_SECOND as f64
}

/// The end of the picture that stood still the longest, in packets, as the others are half drawn.
/// The title is the first thing to be drawn and then wiped, so this looks no further than that.
fn find(packets: &[Packet]) -> usize {
    let mut screen = Screen::default();
    let (mut now, mut last) = (vec![0; RGBA_LEN], vec![0; RGBA_LEN]);
    let (mut filled, mut fullest) = (0.0, 0.0);
    let mut still = 0;
    let mut best = (0, 0);
    for (look, chunk) in packets.chunks(STEP).enumerate() {
        let end = look * STEP + chunk.len();
        let mut changed = look == 0;
        for (i, packet) in chunk.iter().enumerate() {
            if let Some(command) = Command::parse(packet) {
                changed |= screen.apply(look * STEP + i, &command);
            }
        }
        // Drawing it is slow, and it's often the same as last time.
        if changed {
            std::mem::swap(&mut now, &mut last);
            screen.render(&mut now, Alpha::Opaque);
            changed = now != last;
        }
        if changed {
            filled = screen.filled();
        }
        if fullest > SOMETHING && filled < fullest * 0.35 {
            break;
        }
        fullest = f64::max(fullest, filled);
        still = if changed { 1 } else { still + 1 };
        if filled > SOMETHING && still >= best.0 {
            best = (still, end);
        }
    }
    best.1
}
