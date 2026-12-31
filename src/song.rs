use crate::command::GRAPHICS;
use crate::parity::{self, Outcome};
use crate::{mcg, Command, Packet, PACKET_LEN};

/// Whether a file still has the parity from its disc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parity {
    /// It does, and it was used.
    Present,
    /// It was stripped or overwritten, so nothing could be checked.
    Missing,
}

/// What was found, and put right, while reading a file. Counts are graphics packets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    /// Whether the file had parity.
    pub parity: Parity,
    /// Graphics packets in the file, not counting any that were lost.
    pub graphics: usize,
    /// Damaged packets that were put right exactly.
    pub repaired: usize,
    /// Packets too damaged to save. They were dropped, because a wrong instruction does more harm
    /// than a missing one.
    pub lost: usize,
}

/// A whole song's graphics.
#[derive(Clone, Debug)]
pub struct Song {
    packets: Vec<Packet>,
    report: Report,
}

impl Song {
    /// Reads a `.cdg` or `.mcg` file, repairing it if it has parity (`.mcg` never does).
    ///
    /// Any bytes work: what can't be read is skipped, and part of a packet at the end is ignored.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut song = Self::from_bytes_unrepaired(bytes);
        if !mcg::is_mcg(bytes) && song.has_parity() {
            song.repair();
        }
        song
    }

    /// Reads a `.cdg` or `.mcg` file as it is, damage and all, as most players do.
    pub fn from_bytes_unrepaired(bytes: &[u8]) -> Self {
        let packets = mcg::unpack(bytes).unwrap_or_else(|| {
            // The two high bits belong to other parts of the disc, and some rips leave them in.
            let symbols = |chunk: &[u8]| std::array::from_fn(|i| chunk[i] & 0x3F);
            bytes.chunks_exact(PACKET_LEN).map(symbols).collect()
        });
        let graphics = packets.iter().filter(|packet| packet[0] == GRAPHICS).count();
        let report = Report { parity: Parity::Missing, graphics, repaired: 0, lost: 0 };
        Self { packets, report }
    }

    /// True if most graphics packets agree with their parity, give or take one symbol. Chance
    /// agreement is under 1 in 10,000.
    fn has_parity(&self) -> bool {
        let agreeing = self
            .packets
            .iter()
            .filter(|packet| packet[0] == GRAPHICS)
            .filter(|&&packet| {
                matches!(parity::repair(&mut packet.clone()), Outcome::Clean | Outcome::Fixed(1))
            })
            .count();
        agreeing * 2 > self.report.graphics
    }

    fn repair(&mut self) {
        let mut report = Report { parity: Parity::Present, graphics: 0, repaired: 0, lost: 0 };
        for packet in &mut self.packets {
            let was_graphics = packet[0] == GRAPHICS;
            let before = *packet;
            let outcome = match parity::repair(packet) {
                Outcome::Fixed(2) if !is_plausible(packet) => Outcome::Failed,
                outcome => outcome,
            };
            if outcome == Outcome::Failed {
                *packet = [0; PACKET_LEN];
                report.lost += usize::from(was_graphics);
            } else if packet[0] == GRAPHICS {
                report.graphics += 1;
                report.repaired += usize::from(*packet != before);
            }
        }
        self.report = report;
    }

    /// What was found while reading.
    pub fn report(&self) -> Report {
        self.report
    }

    /// The song's packets.
    pub fn packets(&self) -> &[Packet] {
        &self.packets
    }

    /// The song as a `.cdg` file, with any repairs.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.packets.concat()
    }
}

/// Whether a two-symbol repair gave something a disc would really contain. Noise that happens to
/// decode rarely does.
fn is_plausible(packet: &Packet) -> bool {
    if packet[0] != GRAPHICS {
        // Filler. It draws nothing, so it can't do harm.
        return true;
    }
    let data = &packet[4..20];
    match Command::parse(packet) {
        None => false,
        Some(Command::Draw(_) | Command::Xor(_)) => data[0] < 16 && data[1] < 16 && data[2] < 18,
        Some(Command::Clear { .. }) => data[0] < 16 && data[1] < 16 && data[2..].iter().all(|&x| x == 0),
        Some(Command::Border { .. }) => data[0] < 16 && data[1..].iter().all(|&x| x == 0),
        Some(_) => true,
    }
}
