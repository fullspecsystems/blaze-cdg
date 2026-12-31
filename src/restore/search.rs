//! Finds the packet that best explains a damaged one.
//!
//! With more than two bad symbols, many different packets agree with the parity. This lists them,
//! and scores each by where the damage would have to be and how well it fits the song.

use super::style::{is_tile, Context, Style};
use crate::command::GRAPHICS;
use crate::parity::{self, div, mul, power, syndromes};
use crate::{Packet, PACKET_LEN};
use std::sync::OnceLock;

/// Four symbols to change, and what to multiply the syndromes by to get each one's error.
struct Quad {
    symbols: [usize; 4],
    factors: [[u8; 4]; 4],
}

impl Quad {
    /// Solves for errors at these symbols in general, by Lagrange interpolation.
    fn new(symbols: [usize; 4]) -> Self {
        let x = symbols.map(|symbol| power(PACKET_LEN - 1 - symbol));
        let factors = std::array::from_fn(|i| {
            let [a, b, c]: [u8; 3] = std::array::from_fn(|k| x[(i + 1 + k) % 4]);
            let divisor = mul(mul(x[i] ^ a, x[i] ^ b), x[i] ^ c);
            let factors = [mul(mul(a, b), c), mul(a, b) ^ mul(a, c) ^ mul(b, c), a ^ b ^ c, 1];
            factors.map(|factor| div(factor, divisor))
        });
        Self { symbols, factors }
    }

    fn errors(&self, products: &Products) -> [u8; 4] {
        self.factors.map(|factors| (0..4).fold(0, |sum, i| sum ^ products.0[i][usize::from(factors[i])]))
    }
}

/// Each syndrome times everything.
struct Products([[u8; 64]; 4]);

impl Products {
    fn new(packet: &Packet) -> Self {
        Self(syndromes(packet).map(|syndrome| std::array::from_fn(|x| mul(syndrome, x as u8))))
    }
}

/// Every choice of four symbols, in order.
fn quads() -> &'static [Quad] {
    static QUADS: OnceLock<Vec<Quad>> = OnceLock::new();
    QUADS.get_or_init(|| {
        let mut quads = Vec::with_capacity(10_626);
        for a in 0..PACKET_LEN {
            for b in a + 1..PACKET_LEN {
                for c in b + 1..PACKET_LEN {
                    quads.extend((c + 1..PACKET_LEN).map(|d| Quad::new([a, b, c, d])));
                }
            }
        }
        quads
    })
}

#[derive(Clone, Copy)]
struct Candidate {
    score: f64,
    packet: Packet,
}

/// The best explanation of a damaged packet.
pub struct Answer {
    pub packet: Packet,
    /// How much better it is than the next best packet.
    pub lead: f64,
    /// How much better it is than "none of these": that the truth was never listed.
    pub over_none: f64,
}

pub struct Search<'a> {
    style: &'a Style,
    context: &'a Context<'a>,
    received: &'a Packet,
    /// The chance that each symbol is bad.
    bad: [f64; PACKET_LEN],
    /// The score if no symbol is bad, and what each bad one changes it by (always less).
    base: f64,
    cost: [f64; PACKET_LEN],
    best: Candidate,
    second: Candidate,
}

impl<'a> Search<'a> {
    pub fn new(
        style: &'a Style,
        context: &'a Context<'a>,
        received: &'a Packet,
        bad: [f64; PACKET_LEN],
    ) -> Self {
        let bad = bad.map(|chance| chance.clamp(1e-5, 0.98));
        let nothing = Candidate { score: -1e9, packet: [255; PACKET_LEN] };
        let mut search = Self {
            style,
            context,
            received,
            bad,
            base: bad.iter().map(|chance| (1.0 - chance).ln()).sum(),
            cost: bad.map(|chance| (chance / 63.0).ln() - (1.0 - chance).ln()),
            best: nothing,
            second: nothing,
        };
        search.try_nearby();
        search
    }

    pub fn answer(&self) -> Answer {
        Answer {
            packet: self.best.packet,
            lead: self.best.score - self.second.score,
            over_none: self.best.score - self.none(),
        }
    }

    /// How far behind the best answer this packet is.
    pub fn shortfall(&self, packet: &Packet) -> f64 {
        let score = self.base + self.cost_of(packet, 0) + self.style.fit(packet, self.context);
        self.best.score - score
    }

    /// True if a packet with this much against it can't matter, however well it fits.
    fn is_hopeless(&self, damage: f64) -> bool {
        damage + 2.0 < self.second.score
    }

    fn offer(&mut self, packet: &Packet, damage: f64) {
        if self.is_hopeless(damage) {
            return;
        }
        let score = damage + self.style.fit(packet, self.context);
        if *packet == self.best.packet {
            self.best.score = self.best.score.max(score);
        } else if score > self.best.score {
            self.second = self.best;
            self.best = Candidate { score, packet: *packet };
        } else if score > self.second.score {
            self.second = Candidate { score, packet: *packet };
        }
    }

    /// The cost of the symbols where `packet` differs from what was received.
    fn cost_of(&self, packet: &[u8], first: usize) -> f64 {
        let differs = |&(i, &symbol): &(usize, &u8)| symbol != self.received[first + i];
        packet.iter().enumerate().filter(differs).map(|(i, _)| self.cost[first + i]).sum()
    }

    /// Tries every packet within four symbols of the one received, then within four of it with its
    /// first eight symbols replaced by what the neighbours suggest.
    fn try_nearby(&mut self) {
        self.try_quads(self.received, self.base, quads(), true);
        let after_header = quads().partition_point(|quad| quad.symbols[0] < 8);
        for header in self.headers() {
            let mut packet = *self.received;
            packet[..8].copy_from_slice(&header);
            let damage = self.base + self.cost_of(&header, 0);
            self.try_quads(&packet, damage, &quads()[after_header..], false);
        }
    }

    fn try_quads(&mut self, packet: &Packet, damage: f64, quads: &[Quad], check_command: bool) {
        let products = Products::new(packet);
        for quad in quads {
            let errors = quad.errors(&products);
            let mut damage = damage;
            let mut fixed = *packet;
            for (&symbol, &error) in quad.symbols.iter().zip(&errors) {
                if error != 0 {
                    damage += self.cost[symbol];
                    fixed[symbol] ^= error;
                }
            }
            if self.is_hopeless(damage) {
                continue;
            }
            if check_command {
                let known = matches!(fixed[0], 0 | GRAPHICS) || self.style.has_packet(&fixed);
                if !known || !parity::command_agrees(&fixed) {
                    continue;
                }
            }
            self.offer(&fixed, damage);
        }
    }

    /// First eight symbols that would make sense here: a tile in step with a neighbour, or what was
    /// received.
    fn headers(&self) -> Vec<[u8; 8]> {
        let r = self.received;
        let mut headers: Vec<[u8; 8]> = Vec::new();
        let mut add = |instruction, colors: [u8; 2], row: i32, column: i32| {
            if (0..18).contains(&row) && (0..50).contains(&column) && colors[0] < 16 && colors[1] < 16 {
                let mut header = [GRAPHICS, instruction, 0, 0, colors[0], colors[1], row as u8, column as u8];
                parity::encode_command(&mut header);
                if !headers.contains(&header) {
                    headers.push(header);
                }
            }
        };
        for (neighbor, direction) in [(self.context.before, 1), (self.context.after, -1)] {
            let Some((tile, distance)) = neighbor.filter(|(packet, _)| is_tile(packet)) else {
                continue;
            };
            let colors = [tile[4], tile[5]];
            let (row, column) = (i32::from(tile[6] & 31), i32::from(tile[7]));
            for (rows, columns) in self.style.usual_steps(distance) {
                add(tile[1], colors, row + direction * rows, column + direction * columns);
            }
            add(tile[1], colors, r[6].into(), r[7].into());
        }
        if matches!(r[1], 6 | 38) {
            add(r[1], [r[4], r[5]], r[6].into(), r[7].into());
        }
        headers
    }

    /// For a packet that is mostly gone: tries every shape the song has drawn, then every way to
    /// fill in one or two symbols more than the parity can.
    pub fn try_shapes(&mut self) {
        let blank = [0; PACKET_LEN];
        self.offer(&blank, self.base + self.cost_of(&blank, 0));
        let style = self.style;
        let headers: Vec<_> =
            self.headers().into_iter().map(|header| (header, self.cost_of(&header, 0))).collect();
        for shape in &style.shapes {
            let damage = self.base + self.cost_of(shape, 8);
            if self.is_hopeless(damage) {
                continue;
            }
            for (header, cost) in &headers {
                if self.is_hopeless(damage + cost) {
                    continue;
                }
                let mut packet = blank;
                packet[..8].copy_from_slice(header);
                packet[8..20].copy_from_slice(shape);
                parity::encode_packet(&mut packet);
                self.offer(&packet, damage + cost + self.cost_of(&packet[20..], 20));
            }
        }

        let missing: Vec<usize> = (8..PACKET_LEN).filter(|&symbol| self.bad[symbol] > 0.3).collect();
        let (guessed, rest) = match missing[..] {
            [a, ref rest @ ..] if rest.len() == 4 => (vec![a], rest),
            [a, b, ref rest @ ..] if rest.len() == 4 => (vec![a, b], rest),
            _ => return,
        };
        if guessed.iter().any(|&symbol| symbol > 19) {
            return;
        }
        let quad = Quad::new([rest[0], rest[1], rest[2], rest[3]]);
        for (header, _) in &headers {
            let mut packet = *self.received;
            packet[..8].copy_from_slice(header);
            for guess in 0..64usize.pow(guessed.len() as u32) {
                for (i, &symbol) in guessed.iter().enumerate() {
                    packet[symbol] = (guess >> (6 * i) & 63) as u8;
                }
                let mut packet = packet;
                let errors = quad.errors(&Products::new(&packet));
                for (&symbol, error) in quad.symbols.iter().zip(errors) {
                    packet[symbol] ^= error;
                }
                self.offer(&packet, self.base + self.cost_of(&packet, 0));
            }
        }
    }

    /// The score of the truth being a packet that was never listed: one with five or more bad
    /// symbols that fits the song about as well as most.
    fn none(&self) -> f64 {
        // The chance of each number of bad symbols.
        let mut count = [0.0; PACKET_LEN + 1];
        count[0] = 1.0;
        for bad in self.bad {
            for k in (0..count.len()).rev() {
                let from_fewer = if k > 0 { count[k - 1] * bad } else { 0.0 };
                count[k] = count[k] * (1.0 - bad) + from_fewer;
            }
        }
        let total: f64 = (5..count.len())
            .map(|k| {
                let known = if k < 14 { (24 - k) as f64 / 20.0 } else { 0.5 };
                count[k] * (self.style.typical * known - k as f64 * 63f64.ln()).exp()
            })
            .sum();
        total.max(1e-300).ln()
    }
}
