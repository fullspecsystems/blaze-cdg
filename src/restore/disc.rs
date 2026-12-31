//! Where a packet's symbols lie on the disc, and so where the damage probably is.
//!
//! A packet isn't in one place. Its 24 symbols are spread over the space of eight packets, mixed
//! with its neighbours', so that a scratch does a little harm to many packets. Back in disc order,
//! a scratch is a streak again.

use super::State;
use crate::{Packet, PACKET_LEN};

/// How far each symbol of a packet lies from the packet's start.
const OFFSETS: [usize; PACKET_LEN] = [
    0, 66, 125, 191, 100, 50, 150, 175, 8, 33, 58, 83, 108, 133, 158, 183, 16, 41, 25, 91, 116, 141, 166, 75,
];

/// How many packets later than its packet's start a symbol lies (0 to 7).
pub fn delay(symbol: usize) -> usize {
    OFFSETS[symbol] / PACKET_LEN
}

#[derive(Clone, Copy, PartialEq)]
enum Symbol {
    Good,
    Bad,
    /// Part of a packet that hasn't been worked out.
    Unsure,
    /// Beyond the end of the file.
    Absent,
}

/// The chance that each symbol on the disc is bad.
pub struct Damage(Vec<f32>);

impl Damage {
    /// Works it out from the packets already put right, with a two-state hidden Markov model: the
    /// disc is either fine or scratched, and tends to stay as it is from one symbol to the next.
    pub fn find(raw: &[Packet], packets: &[Packet], states: &[State]) -> Self {
        let mut symbols = vec![Symbol::Absent; (raw.len() + 8) * PACKET_LEN];
        for (i, state) in states.iter().enumerate() {
            for (j, offset) in OFFSETS.iter().enumerate() {
                symbols[i * PACKET_LEN + offset] = match state {
                    State::Lost | State::Seam => Symbol::Unsure,
                    _ if raw[i][j] == packets[i][j] => Symbol::Good,
                    _ => Symbol::Bad,
                };
            }
        }

        // How often a bad symbol is followed by another.
        let (mut pairs, mut both) = (1.0, 0.3);
        for pair in symbols.windows(2).filter(|pair| pair[0] == Symbol::Bad) {
            match pair[1] {
                Symbol::Good => pairs += 1.0,
                Symbol::Bad => (pairs, both) = (pairs + 1.0, both + 1.0),
                _ => {}
            }
        }
        let stay = f64::clamp(both / pairs, 0.05, 0.985);

        // The chance of entering a scratch here, given how bad the area is.
        let enter: Vec<f32> = local_rate(&symbols)
            .into_iter()
            .map(|rate| {
                let rate = f64::from(rate).clamp(0.002, 0.45);
                (rate * (1.0 - stay) / (1.0 - rate)).min(0.5) as f32
            })
            .collect();

        // Forward, then backward. A good stretch almost never holds a bad symbol. A scratched one
        // holds a good symbol only by luck.
        let if_fine = |symbol| if symbol == Symbol::Bad { 1e-4 } else { 1.0 };
        let if_scratched = |symbol| if symbol == Symbol::Good { 1.0 / 64.0 } else { 1.0 };
        let (mut fine, mut scratched) = (0.99, 0.01);
        let mut forward = Vec::with_capacity(symbols.len());
        for (&symbol, &enter) in symbols.iter().zip(&enter) {
            let enter = f64::from(enter);
            let a = (fine * (1.0 - enter) + scratched * (1.0 - stay)) * if_fine(symbol);
            let b = (fine * enter + scratched * stay) * if_scratched(symbol);
            (fine, scratched) = (a / (a + b), b / (a + b));
            forward.push([fine as f32, scratched as f32]);
        }
        let mut chance = vec![0.0; symbols.len()];
        (fine, scratched) = (1.0, 1.0);
        for i in (0..symbols.len()).rev() {
            let a = f64::from(forward[i][0]) * fine;
            let b = f64::from(forward[i][1]) * scratched;
            chance[i] = (b / (a + b)) as f32;
            let enter = f64::from(enter[i]);
            let (f, s) = (if_fine(symbols[i]) * fine, if_scratched(symbols[i]) * scratched);
            let (a, b) = ((1.0 - enter) * f + enter * s, (1.0 - stay) * f + stay * s);
            (fine, scratched) = (a / (a + b), b / (a + b));
        }
        Self(chance)
    }

    /// The chance that each symbol of a packet is bad.
    pub fn of_packet(&self, index: usize) -> [f64; PACKET_LEN] {
        OFFSETS.map(|offset| f64::from(self.0[index * PACKET_LEN + offset]))
    }
}

/// The share of symbols that are bad around each place, weighted towards the nearest few hundred.
fn local_rate(symbols: &[Symbol]) -> Vec<f32> {
    const KEEP: f64 = 1.0 - 1.0 / 250.0;
    let badness = |symbol| match symbol {
        Symbol::Bad => 1.0,
        Symbol::Unsure => 0.15,
        _ => 0.0,
    };
    let mut rate = Vec::with_capacity(symbols.len());
    let (mut sum, mut weight) = (0.0, 0.0);
    for &symbol in symbols {
        sum = sum * KEEP + badness(symbol);
        weight = weight * KEEP + 1.0;
        rate.push((sum / weight * 0.5) as f32);
    }
    (sum, weight) = (0.0, 0.0);
    for (rate, &symbol) in rate.iter_mut().zip(symbols).rev() {
        *rate += (sum / (weight + 1e-9) * 0.5) as f32;
        sum = sum * KEEP + badness(symbol);
        weight = weight * KEEP + 1.0;
    }
    rate
}
