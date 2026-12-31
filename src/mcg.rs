//! CAVS's `.mcg` format, worked out from a sample song and the CAVS "Decoder CDG" converter (2004).
//!
//! It is CD+G with the empty packets, parity and repeated clears left out:
//!
//! - A 16-byte header: `CAVSMC`, two bytes of version, four unknown, then the size of the records
//!   (32-bit).
//! - 16-byte records, lightly scrambled: the instruction is XORed with 0x7F and swapped with
//!   another byte, and the time is XORed with a count that starts at 256.
//! - A 16-byte footer, which holds a serial number.
//!
//! Numbers are little-endian. A record's time is in CD sectors, 75 a second, and up to four
//! records share each one, just as four packets share a sector on the disc.

use crate::command::GRAPHICS;
use crate::{parity, Packet, PACKET_LEN};

const MAGIC: &[u8] = b"CAVSMC";
const RECORD_LEN: usize = 16;
const PACKETS_PER_SECTOR: usize = 4;

pub(crate) fn is_mcg(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

/// Turns an `.mcg` file back into the packets it was made from, with fresh parity. Returns `None`
/// if it isn't one.
pub(crate) fn unpack(bytes: &[u8]) -> Option<Vec<Packet>> {
    if !is_mcg(bytes) {
        return None;
    }
    let (header, rest) = bytes.split_at_checked(RECORD_LEN)?;
    let size = u32::from_le_bytes([header[12], header[13], header[14], header[15]]) as usize;
    let records = &rest[..size.min(rest.len())];

    let mut packets: Vec<Packet> = Vec::new();
    let mut last_sector = None;
    let mut slot = 0;
    for (i, record) in records.chunks_exact(RECORD_LEN).enumerate() {
        let sector = u16::from_le_bytes([record[14], record[15]]) ^ (i as u16).wrapping_add(256);
        slot = if last_sector == Some(sector) { slot + 1 } else { 0 };
        last_sector = Some(sector);
        let index = usize::from(sector) * PACKETS_PER_SECTOR + slot;
        if index >= packets.len() {
            packets.resize(index + 1, [0; PACKET_LEN]);
        }
        if let Some(packet) = packet(record) {
            packets[index] = packet;
        }
    }
    Some(packets)
}

fn packet(record: &[u8]) -> Option<Packet> {
    let mut fields = [0; 12];
    fields[..4].copy_from_slice(&[record[1], record[0], record[3], record[2]]);
    fields[4..].copy_from_slice(&record[5..13]);

    let mut packet = [0; PACKET_LEN];
    packet[0] = GRAPHICS;
    let data = &mut packet[4..20];
    let instruction = match record[4] ^ 0x7F {
        0 => {
            data[..2].copy_from_slice(&[fields[0] & 15, fields[0] >> 4]);
            1
        }
        1 => {
            data[0] = fields[0] & 15;
            2
        }
        kind @ (2 | 3) => {
            spread(&fields, data);
            28 + kind
        }
        kind @ (4 | 5) => {
            data[..4].copy_from_slice(&[fields[0] & 15, fields[0] >> 4, fields[1] & 63, fields[2] & 63]);
            spread(&fields[3..], &mut data[4..]);
            if kind == 4 {
                6
            } else {
                38
            }
        }
        kind @ (6 | 7) => {
            for (to, from) in data.iter_mut().zip(&fields[..6]) {
                *to = from & 63;
            }
            if kind == 6 {
                20
            } else {
                24
            }
        }
        _ => return None,
    };
    packet[1] = instruction;
    parity::encode(&mut packet);
    Some(packet)
}

/// Spreads each three bytes over four six-bit symbols.
fn spread(bytes: &[u8], symbols: &mut [u8]) {
    for (from, to) in bytes.chunks_exact(3).zip(symbols.chunks_exact_mut(4)) {
        let bits = u32::from_be_bytes([0, from[0], from[1], from[2]]);
        for (i, symbol) in to.iter_mut().enumerate() {
            *symbol = (bits >> (18 - 6 * i) & 63) as u8;
        }
    }
}
