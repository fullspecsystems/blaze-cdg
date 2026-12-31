//! What a song's graphics are like, learned from its good packets, and how well a packet would fit
//! in at a given place.

use super::State;
use crate::command::GRAPHICS;
use crate::Packet;
use std::collections::HashMap;

/// Twelve rows of pixels, as a tile packet holds them.
pub type Shape = [u8; 12];

/// How many packets apart two tiles can be and still say something about each other.
const REACH: usize = 24;
/// Rows times columns: the chance of a tile's place when nothing is known.
const ANYWHERE: f64 = 1.0 / 900.0;
/// The score of a packet that no disc would hold.
const IMPOSSIBLE: f64 = -200.0;
/// A song has a few hundred shapes. This only stops an odd file from taking all day.
const MAX_SHAPES: usize = 20_000;

pub fn is_blank(packet: &Packet) -> bool {
    packet.iter().all(|&symbol| symbol == 0)
}

/// True if the packet draws a tile, plain or XOR.
pub fn is_tile(packet: &Packet) -> bool {
    packet[0] == GRAPHICS && matches!(packet[1], 6 | 38)
}

pub fn shape(packet: &Packet) -> Shape {
    std::array::from_fn(|i| packet[8 + i])
}

/// Everything but the parity, to look packets up by.
fn contents(packet: &Packet) -> [u8; 20] {
    std::array::from_fn(|i| packet[i])
}

fn ln(x: f64) -> f64 {
    x.max(1e-300).ln()
}

/// Rows and columns from one tile to another.
fn step(from: &Packet, to: &Packet) -> (i32, i32) {
    let row = |packet: &Packet| i32::from(packet[6] & 31);
    (row(to) - row(from), i32::from(to[7]) - i32::from(from[7]))
}

/// What comes a certain number of packets after a tile.
#[derive(Default)]
struct Rhythm {
    steps: HashMap<(i32, i32), u32>,
    tiles: f64,
    blank: f64,
    all: f64,
    /// The usual steps, most common first.
    usual: Vec<(i32, i32)>,
}

/// What lies around the place a packet would go.
#[derive(Default)]
pub struct Context<'a> {
    /// Where that is in the song.
    pub index: usize,
    /// The nearest graphics packet before, and how many packets back it is.
    pub before: Option<(&'a Packet, usize)>,
    /// The nearest one after, and how far on it is.
    pub after: Option<(&'a Packet, usize)>,
    /// How many of the nearest packets are known, and how many of those are blank.
    pub near: u32,
    pub near_blank: u32,
}

pub struct Style {
    known: f64,
    blank: f64,
    tiles: f64,
    instructions: [f64; 64],
    colors: [f64; 256],
    /// How often each row of pixels follows each other row.
    lines: Vec<[f64; 64]>,
    line_totals: [f64; 64],
    packets: HashMap<[u8; 20], u32>,
    shape_counts: HashMap<Shape, u32>,
    /// Every shape in the song, once each.
    pub shapes: Vec<Shape>,
    rhythm: Vec<Rhythm>,
    /// What was drawn at each place on the screen, in order.
    drawn: Vec<Vec<(usize, Shape)>>,
    /// How often a place is drawn twice running with the same shape (it's drawn, then coloured in).
    redrawn: f64,
    /// The usual score of a good packet.
    pub typical: f64,
}

fn place(row: u8, column: u8) -> usize {
    usize::from(row & 31) * 64 + usize::from(column)
}

impl Style {
    pub fn learn(packets: &[Packet], states: &[State]) -> Self {
        let mut style = Self {
            known: 0.0,
            blank: 0.0,
            tiles: 0.0,
            instructions: [0.0; 64],
            colors: [0.0; 256],
            lines: vec![[0.0; 64]; 64],
            line_totals: [0.0; 64],
            packets: HashMap::new(),
            shape_counts: HashMap::new(),
            shapes: Vec::new(),
            rhythm: (0..REACH).map(|_| Rhythm::default()).collect(),
            drawn: vec![Vec::new(); 32 * 64],
            redrawn: 0.0,
            typical: -30.0,
        };
        let (mut repeats, mut same) = (0.0, 0.0);
        for (i, packet) in packets.iter().enumerate().filter(|&(i, _)| states[i].is_known()) {
            style.known += 1.0;
            if is_blank(packet) {
                style.blank += 1.0;
                continue;
            }
            *style.packets.entry(contents(packet)).or_default() += 1;
            if packet[0] != GRAPHICS {
                continue;
            }
            style.instructions[usize::from(packet[1])] += 1.0;
            if !is_tile(packet) {
                continue;
            }
            style.tiles += 1.0;
            style.colors[usize::from((packet[4] & 15) << 4 | packet[5] & 15)] += 1.0;
            let shape = shape(packet);
            let count = style.shape_counts.entry(shape).or_default();
            if *count == 0 && style.shapes.len() < MAX_SHAPES {
                style.shapes.push(shape);
            }
            *count += 1;
            let mut above = 0;
            for line in shape.map(usize::from) {
                style.lines[above][line] += 1.0;
                style.line_totals[above] += 1.0;
                above = line;
            }
            let drawn = &mut style.drawn[place(packet[6], packet[7])];
            if let Some((_, last)) = drawn.last() {
                repeats += 1.0;
                same += f64::from(u8::from(*last == shape));
            }
            drawn.push((i, shape));
            let later = packets.iter().zip(states).skip(i).enumerate().take(REACH).skip(1);
            for (distance, (next, _)) in later.filter(|(_, (_, state))| state.is_known()) {
                let rhythm = &mut style.rhythm[distance];
                rhythm.all += 1.0;
                if is_blank(next) {
                    rhythm.blank += 1.0;
                } else if is_tile(next) {
                    rhythm.tiles += 1.0;
                    *rhythm.steps.entry(step(packet, next)).or_default() += 1;
                }
            }
        }
        if repeats > 0.0 {
            style.redrawn = same / repeats;
        }
        for rhythm in &mut style.rhythm {
            let mut steps: Vec<_> = rhythm.steps.iter().map(|(&step, &count)| (count, step)).collect();
            steps.retain(|&(count, _)| f64::from(count) > 0.015 * rhythm.tiles);
            steps.sort_unstable_by(|a, b| b.cmp(a));
            rhythm.usual = steps.into_iter().take(6).map(|(_, step)| step).collect();
        }
        style.typical = style.typical_fit(packets, states);
        style
    }

    /// The average score of a sample of good graphics packets.
    fn typical_fit(&self, packets: &[Packet], states: &[State]) -> f64 {
        let (mut sum, mut count) = (0.0, 0.0);
        for i in (7..packets.len().saturating_sub(7)).step_by(1 + packets.len() / 3000) {
            if states[i] != State::Clean || packets[i][0] != GRAPHICS {
                continue;
            }
            let is_graphics = |&k: &usize| states[k].is_known() && packets[k][0] == GRAPHICS;
            let with_distance = |k: usize| (&packets[k], k.abs_diff(i));
            let context = Context {
                index: i,
                before: (i - 6..i).rev().find(is_graphics).map(with_distance),
                after: (i + 1..i + 7).find(is_graphics).map(with_distance),
                near: 1,
                near_blank: 0,
            };
            let fit = self.fit(&packets[i], &context);
            if fit > -90.0 {
                sum += fit;
                count += 1.0;
            }
        }
        if count > 0.0 {
            sum / count
        } else {
            -30.0
        }
    }

    /// The usual steps from a tile to one this many packets later.
    pub fn usual_steps(&self, distance: usize) -> &[(i32, i32)] {
        self.rhythm.get(distance).map_or(&[], |rhythm| &rhythm.usual)
    }

    /// True if the song holds this same packet somewhere.
    pub fn has_packet(&self, packet: &Packet) -> bool {
        self.packets.contains_key(&contents(packet))
    }

    fn step_chance(&self, from: &Packet, to: &Packet, distance: usize) -> f64 {
        let Some(rhythm) = self.rhythm.get(distance) else { return ANYWHERE };
        let count = rhythm.steps.get(&step(from, to)).copied().unwrap_or(0);
        0.96 * f64::from(count) / (rhythm.tiles + 2.0) + 0.04 * ANYWHERE
    }

    fn blank_chance(&self, context: &Context) -> f64 {
        let (mut sum, mut weight) = (0.0, 0.0);
        for (_, distance) in [context.before, context.after].into_iter().flatten() {
            if let Some(rhythm) = self.rhythm.get(distance).filter(|rhythm| rhythm.all > 20.0) {
                sum += rhythm.blank / rhythm.all;
                weight += 1.0;
            }
        }
        let nearby = (f64::from(context.near_blank) + self.blank / self.known.max(1.0))
            / (f64::from(context.near) + 1.0);
        let chance = if weight > 0.0 { (sum + nearby * 0.5) / (weight + 0.5) } else { nearby };
        chance * 0.98 + 0.0005
    }

    /// How likely this packet is at this place, as a natural logarithm.
    pub fn fit(&self, packet: &Packet, context: &Context) -> f64 {
        if is_blank(packet) {
            return ln(self.blank_chance(context));
        }
        let copies = || f64::from(self.packets.get(&contents(packet)).copied().unwrap_or(0));
        if packet[0] != GRAPHICS {
            return ln(0.9 * copies() / self.known.max(1.0));
        }
        let before = context.before.map(|(packet, _)| packet);
        let after = context.after.map(|(packet, _)| packet);
        let graphics = self.known - self.blank + 1.0;
        let mut fit = ln(1.0 - self.blank_chance(context));

        let usual = self.instructions[usize::from(packet[1])] / graphics;
        let mut chance = 0.1 * usual + 1e-7;
        for neighbor in [before, after] {
            chance += 0.45 * neighbor.map_or(usual, |n| f64::from(u8::from(n[1] == packet[1])));
        }
        fit += ln(chance);
        if !is_tile(packet) {
            return fit + ln(0.6 * copies() / graphics + 1e-16);
        }
        if packet[4] > 15 || packet[5] > 15 || packet[6] > 17 || packet[7] > 49 {
            return IMPOSSIBLE;
        }

        let before = context.before.filter(|(packet, _)| is_tile(packet));
        let after = context.after.filter(|(packet, _)| is_tile(packet));
        let usual = self.colors[usize::from(packet[4] << 4 | packet[5])] / (self.tiles + 1.0);
        let mut chance = 0.1 * usual + 1e-5;
        for neighbor in [before, after] {
            chance += 0.45 * neighbor.map_or(usual, |(n, _)| f64::from(u8::from(n[4..6] == packet[4..6])));
        }
        fit += ln(chance);

        fit += match (before, after) {
            (None, None) => ln(ANYWHERE),
            (Some((b, distance)), None) => ln(self.step_chance(b, packet, distance)),
            (None, Some((a, distance))) => ln(self.step_chance(packet, a, distance)),
            (Some((b, back)), Some((a, on))) => {
                ln(self.step_chance(b, packet, back)) + ln(self.step_chance(packet, a, on)) - ln(ANYWHERE)
            }
        };

        let shape = shape(packet);
        let mut by_line = 1.0;
        let mut above = 0;
        for line in shape.map(usize::from) {
            by_line *= (self.lines[above][line] + 0.25) / (self.line_totals[above] + 16.0);
            above = line;
        }
        let count = f64::from(self.shape_counts.get(&shape).copied().unwrap_or(0));
        let mut chance = (1.0 - 0.8 * self.redrawn) * (0.5 * count / (self.tiles + 1.0) + 0.4 * by_line);
        let drawn = &self.drawn[place(packet[6], packet[7])];
        let earlier = drawn[..drawn.partition_point(|&(i, _)| i < context.index)].last();
        let later = drawn.get(drawn.partition_point(|&(i, _)| i <= context.index));
        for (_, neighbor) in [earlier, later].into_iter().flatten() {
            chance += 0.4 * self.redrawn * f64::from(u8::from(*neighbor == shape));
        }
        fit + ln(chance)
    }
}
