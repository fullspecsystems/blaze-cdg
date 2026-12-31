use crate::command::GRAPHICS;
use crate::parity::{self, Outcome};
use crate::{lyrics, mcg, pages, restore, title, Command, Lyrics, Packet, Page, PACKET_LEN};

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
    /// Packets worked out from the rest of the song. These are very likely right, but not proven.
    /// Only [`Song::restored`] does this.
    pub restored: usize,
    /// Packets too damaged to save. They were dropped, because a wrong instruction does more harm
    /// than a missing one.
    pub lost: usize,
}

/// A whole song's graphics.
#[derive(Clone, Debug)]
pub struct Song {
    packets: Vec<Packet>,
    /// Packets that were changed, as they came.
    received: Vec<(usize, Packet)>,
    report: Report,
}

impl Song {
    /// Reads a `.cdg` or `.mcg` file, repairing it if it has parity (`.mcg` never does).
    ///
    /// This is quick, and makes only the repairs that the parity proves. [`Song::restored`] can do
    /// more.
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
        let report = Report { parity: Parity::Missing, graphics, repaired: 0, restored: 0, lost: 0 };
        Self { packets, received: Vec::new(), report }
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
        let mut report = Report { parity: Parity::Present, graphics: 0, repaired: 0, restored: 0, lost: 0 };
        for (i, packet) in self.packets.iter_mut().enumerate() {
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
            if *packet != before {
                self.received.push((i, before));
            }
        }
        self.report = report;
    }

    /// Works out damage that parity alone can't, and gives the better song. Gives nothing if there's
    /// nothing to add, or if `stop` says so.
    ///
    /// It deals with packets that have more than two bad symbols, and with places where the drive
    /// that ripped the disc lost its place. It learns what this song's graphics are like, then looks
    /// for the packet that best explains each damaged one. If none is a clear winner, the packet
    /// stays out.
    ///
    /// Most songs need nothing and take a few milliseconds. A bad one can take a second or more, so
    /// play the song as it is and do this in the background. `stop` is asked often: return true to
    /// give up.
    ///
    /// ```
    /// # let bytes = include_bytes!("../demo/copilot-scratched.cdg");
    /// let mut song = blaze_cdg::Song::from_bytes(bytes);
    /// if let Some(better) = song.restored(|| false) {
    ///     song = better;
    /// }
    /// # assert!(song.report().restored > 0);
    /// ```
    pub fn restored(&self, stop: impl Fn() -> bool) -> Option<Self> {
        if self.report.parity == Parity::Missing {
            return None;
        }
        let mut raw = self.packets.clone();
        for &(i, packet) in &self.received {
            raw[i] = packet;
        }
        let (packets, report) = restore::restore(raw, &stop)?;
        (packets != self.packets).then_some(Self { packets, received: Vec::new(), report })
    }

    /// A moment when the title card is showing, in seconds. It makes a good thumbnail, as most songs
    /// start with an empty screen.
    ///
    /// It's a good guess: a few songs have no title card, or have the label's logo first.
    pub fn title_seconds(&self) -> f64 {
        title::seconds(&self.packets)
    }

    /// Finds each finished screen, usually a few lines of lyrics, so that something else can read
    /// the words as text. The title card and any credits are among them.
    ///
    /// It plays the whole song to do this, which takes a small part of a second.
    pub fn pages(&self) -> Vec<Page> {
        pages::find(&self.packets)
    }

    /// Reads the lyrics from the picture, with the time of each word.
    ///
    /// It knows the letters of the common karaoke fonts. Check [`Lyrics::share_read`]: with a font
    /// it doesn't know, it reads little or nothing. [`Song::pages`] is for those.
    ///
    /// This is a small part of a second's work.
    pub fn lyrics(&self) -> Lyrics {
        lyrics::read(&self.pages())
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
/// decode rarely does: most of it disagrees with the command's own parity, and discs never do.
pub(crate) fn is_plausible(packet: &Packet) -> bool {
    if !parity::command_agrees(packet) {
        return false;
    }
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
