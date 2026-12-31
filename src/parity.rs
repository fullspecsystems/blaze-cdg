//! The Reed-Solomon parity that protects each packet.
//!
//! Symbols are elements of GF(64) with polynomial x^6 + x + 1. The last four symbols of a packet
//! (P) protect all 24. Symbols 2 and 3 (Q) protect the first four, which hold the command and
//! instruction. In both codes the first symbol is the highest power.

use crate::{Packet, PACKET_LEN};

const fn exp_table() -> [u8; 126] {
    let mut table = [0; 126];
    let mut value = 1u8;
    let mut i = 0;
    while i < 63 {
        table[i] = value;
        table[i + 63] = value;
        value <<= 1;
        if value & 0x40 != 0 {
            value ^= 0x43;
        }
        i += 1;
    }
    table
}

const fn log_table() -> [u8; 64] {
    let mut table = [0; 64];
    let mut i = 0;
    while i < 63 {
        table[EXP[i] as usize] = i as u8;
        i += 1;
    }
    table
}

/// Powers of the field's generator, twice over so that adding two logs needs no modulo.
const EXP: [u8; 126] = exp_table();
const LOG: [u8; 64] = log_table();

pub(crate) fn mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        EXP[LOG[a as usize] as usize + LOG[b as usize] as usize]
    }
}

/// `b` must not be zero.
pub(crate) fn div(a: u8, b: u8) -> u8 {
    if a == 0 {
        0
    } else {
        EXP[LOG[a as usize] as usize + 63 - LOG[b as usize] as usize]
    }
}

/// The field's generator to a power below 126.
pub(crate) fn power(exponent: usize) -> u8 {
    EXP[exponent]
}

/// All zero if the packet agrees with its P parity.
pub(crate) fn syndromes(packet: &Packet) -> [u8; 4] {
    std::array::from_fn(|root| packet.iter().fold(0, |sum, &symbol| mul(sum, EXP[root]) ^ symbol))
}

/// What [`repair`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The parity already agreed.
    Clean,
    /// This many bad symbols (1 or 2) were put right.
    Fixed(u8),
    /// More than two symbols are bad. The packet was left alone.
    Failed,
}

/// Puts right up to two bad symbols.
///
/// Pure noise looks like a two-symbol error about 6% of the time, so check that a packet with
/// `Fixed(2)` makes sense before trusting it.
pub fn repair(packet: &mut Packet) -> Outcome {
    let s = syndromes(packet);
    if s == [0; 4] {
        return Outcome::Clean;
    }
    // One bad symbol: each syndrome is the last one times the symbol's locator.
    if s.iter().all(|&x| x != 0) {
        let locator = div(s[1], s[0]);
        if mul(s[1], locator) == s[2] && mul(s[2], locator) == s[3] {
            let power = LOG[locator as usize] as usize;
            if power >= PACKET_LEN {
                return Outcome::Failed;
            }
            packet[PACKET_LEN - 1 - power] ^= s[0];
            return Outcome::Fixed(1);
        }
    }
    // Two: their locators are the roots of x^2 + sum*x + product.
    let det = mul(s[0], s[2]) ^ mul(s[1], s[1]);
    if det == 0 {
        return Outcome::Failed;
    }
    let sum = div(mul(s[0], s[3]) ^ mul(s[1], s[2]), det);
    let product = div(mul(s[1], s[3]) ^ mul(s[2], s[2]), det);
    let mut roots = (0..PACKET_LEN).filter(|&power| {
        let x = EXP[power];
        mul(x, x) ^ mul(sum, x) ^ product == 0
    });
    let (Some(first), Some(second)) = (roots.next(), roots.next()) else {
        return Outcome::Failed;
    };
    let (x1, x2) = (EXP[first], EXP[second]);
    let error2 = div(s[1] ^ mul(s[0], x1), x1 ^ x2);
    let error1 = s[0] ^ error2;
    if error1 == 0 || error2 == 0 {
        return Outcome::Failed;
    }
    packet[PACKET_LEN - 1 - first] ^= error1;
    packet[PACKET_LEN - 1 - second] ^= error2;
    Outcome::Fixed(2)
}

/// Fills in a packet's Q and P parity from its other symbols.
pub fn encode(packet: &mut Packet) {
    encode_command(packet);
    encode_packet(packet);
}

/// Fills in Q alone.
pub(crate) fn encode_command(symbols: &mut [u8]) {
    fill(&mut symbols[..4], 2);
}

/// Fills in P alone.
pub(crate) fn encode_packet(packet: &mut Packet) {
    fill(packet, 4);
}

/// True if the first four symbols agree with their Q parity.
pub(crate) fn command_agrees(packet: &Packet) -> bool {
    let [a, b, c, d, ..] = *packet;
    a ^ b ^ c ^ d == 0 && mul(mul(mul(a, 2) ^ b, 2) ^ c, 2) ^ d == 0
}

/// Replaces the last `count` symbols with the remainder that makes the whole a codeword.
fn fill(symbols: &mut [u8], count: usize) {
    // The product of (x - generator^i), highest power first.
    let mut generator = [1, 0, 0, 0, 0];
    for (root, &power) in EXP[..count].iter().enumerate() {
        for i in (1..=root + 1).rev() {
            generator[i] ^= mul(generator[i - 1], power);
        }
    }
    let data = symbols.len() - count;
    let mut remainder = [0u8; 4];
    for &symbol in &symbols[..data] {
        let lead = symbol ^ remainder[0];
        remainder.copy_within(1..count, 0);
        remainder[count - 1] = 0;
        for i in 0..count {
            remainder[i] ^= mul(lead, generator[i + 1]);
        }
    }
    symbols[data..].copy_from_slice(&remainder[..count]);
}
