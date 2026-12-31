//! Repairs what parity alone can't.
//!
//! Rips are damaged in two ways:
//!
//! - **Scratches** leave more than two bad symbols in a packet. Many packets then agree with the
//!   parity, so the one that best fits the damage and the rest of the song is chosen, if it's a
//!   clear winner.
//! - **Seams** are places where the drive lost its place between two reads and carried on a few
//!   packets early or late. A packet's symbols are spread over eight packets' worth of disc, so the
//!   seven packets before a seam are each part one place and part another.

mod disc;
mod search;
mod style;

use crate::command::GRAPHICS;
use crate::parity::{self, div, mul, power, syndromes, Outcome};
use crate::song::is_plausible;
use crate::{Packet, Parity, Report, PACKET_LEN};
use disc::{delay, Damage};
use search::Search;
use style::{is_blank, Context, Style};

/// How clearly an answer must win, as a difference in natural logarithms.
const CLEAR_LEAD: f64 = 5.0;
/// How far "none of these" is marked down. It's only an estimate, and a cautious one.
const NONE_HANDICAP: f64 = 22.0;
/// How far behind the best answer a repair from parity can be and still be believed.
const BEATEN: f64 = 10.0;
/// Beyond this many hopeless packets, there's too little left to learn from, and it would be slow.
const MAX_LOST: usize = 5_000;
/// The packets of a frame of disc: seams fall on multiples of this.
const SECTOR: usize = 4;
/// How many packets a drive skips when it carries on too late, as far as I've seen.
const SKIP: usize = 8;
/// How many of the 84 late symbols before a double read can be wrong through other damage.
const MAX_STRANGE: usize = 6;
const BLANK: Packet = [0; PACKET_LEN];

/// What is known about a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// It agreed with its parity.
    Clean,
    /// Parity proved the repair.
    Repaired,
    /// It was worked out from the rest of the song.
    Restored,
    /// Nobody knows yet.
    Lost,
    /// It's one of the seven before a seam, which are dealt with separately.
    Seam,
}

impl State {
    fn is_known(self) -> bool {
        !matches!(self, Self::Lost | Self::Seam)
    }
}

/// Repairs a song that has parity, given as it came. Gives nothing if it's too far gone to try, or
/// if told to stop.
pub fn restore(mut raw: Vec<Packet>, stop: &dyn Fn() -> bool) -> Option<(Vec<Packet>, Report)> {
    let rejoined = undo_double_reads(&mut raw);
    let mut packets = raw.clone();
    let mut states: Vec<State> = packets
        .iter_mut()
        .map(|packet| {
            let before = *packet;
            match parity::repair(packet) {
                Outcome::Clean => State::Clean,
                Outcome::Fixed(1) => State::Repaired,
                // Two bad symbols is where noise can pass for a repair, so those have to compete
                // with the other explanations.
                Outcome::Fixed(_) | Outcome::Failed => {
                    *packet = before;
                    State::Lost
                }
            }
        })
        .collect();
    let mut seams = find_seams(&raw, &mut states);
    let lost = states.iter().filter(|&&state| state == State::Lost).count();
    if lost > MAX_LOST {
        return None;
    }
    if lost > 0 || !seams.is_empty() {
        // Each packet worked out says more about its neighbours. Start with the surest.
        for round in 0..8 {
            let lead = CLEAR_LEAD + [4.0, 2.0].get(round).unwrap_or(&0.0);
            if fill_in(&raw, &mut packets, &mut states, lead, stop)? == 0 && round > 1 {
                break;
            }
        }
        keep_parity_fixes(&raw, &mut packets, &mut states);
        if !seams.is_empty() {
            let style = Style::learn(&packets, &states);
            for seam in &mut seams {
                seam.mend(&raw, &packets, &states, &style, stop)?;
            }
        }
    }

    let mut report =
        Report { parity: Parity::Present, graphics: 0, repaired: rejoined, restored: 0, lost: 0 };
    let packets = assemble(&raw, &packets, &states, &seams, &mut report);
    Some((packets, report))
}

/// Works out what packets it can, and gives how many.
fn fill_in(
    raw: &[Packet],
    packets: &mut [Packet],
    states: &mut [State],
    lead: f64,
    stop: &dyn Fn() -> bool,
) -> Option<usize> {
    let lost: Vec<usize> = (0..raw.len()).filter(|&i| states[i] == State::Lost).collect();
    if lost.is_empty() {
        return Some(0);
    }
    let style = Style::learn(packets, states);
    let damage = Damage::find(raw, packets, states);
    let mut found = 0;
    for i in lost {
        if stop() {
            return None;
        }
        let context = surroundings(i, packets, states);
        let mut search = Search::new(&style, &context, &raw[i], damage.of_packet(i));
        let is_clear = |search: &Search| {
            let answer = search.answer();
            (answer.lead.min(answer.over_none + NONE_HANDICAP) > lead).then_some(answer.packet)
        };
        if is_clear(&search).is_none() {
            search.try_shapes();
        }
        if let Some(packet) = is_clear(&search) {
            packets[i] = packet;
            states[i] = State::Restored;
            found += 1;
        }
    }
    Some(found)
}

/// Falls back on parity's own two-symbol repairs, where nothing else was a clear winner and they
/// aren't clearly beaten. This matters for photos and other pictures that look like nothing else in
/// the song.
fn keep_parity_fixes(raw: &[Packet], packets: &mut [Packet], states: &mut [State]) {
    let fixes: Vec<(usize, Packet)> = (0..raw.len())
        .filter(|&i| states[i] == State::Lost)
        .filter_map(|i| {
            let mut packet = raw[i];
            let fixed = parity::repair(&mut packet) != Outcome::Failed && is_plausible(&packet);
            fixed.then_some((i, packet))
        })
        .collect();
    if fixes.is_empty() {
        return;
    }
    let style = Style::learn(packets, states);
    let damage = Damage::find(raw, packets, states);
    for (i, packet) in fixes {
        let context = surroundings(i, packets, states);
        let search = Search::new(&style, &context, &raw[i], damage.of_packet(i));
        if search.shortfall(&packet) < BEATEN {
            packets[i] = packet;
            states[i] = State::Repaired;
        }
    }
}

/// The known packets around a lost one.
fn surroundings<'a>(index: usize, packets: &'a [Packet], states: &[State]) -> Context<'a> {
    let mut context = Context { index, ..Context::default() };
    let before = (index.saturating_sub(19)..index).rev();
    let after = index + 1..packets.len().min(index + 20);
    for i in before.chain(after).filter(|&i| states[i].is_known()) {
        let distance = i.abs_diff(index);
        if distance < 7 || context.near == 0 {
            context.near += 1;
            context.near_blank += u32::from(is_blank(&packets[i]));
        }
        let nearest = if i < index { &mut context.before } else { &mut context.after };
        if nearest.is_none() && packets[i][0] == GRAPHICS {
            *nearest = Some((&packets[i], distance));
        }
    }
    context
}

fn agrees(packet: &Packet) -> bool {
    syndromes(packet) == [0; 4]
}

/// Finds where the drive backed up a little and read the same packets again. Together, the two
/// reads hold every symbol, which the parity proves. Gives the number of graphics packets rejoined.
///
/// Drawing the same XOR tile twice undoes it, so the second copy is blanked. It isn't removed: the
/// rip was cut to the length of the track, so what follows is already in the right place.
fn undo_double_reads(packets: &mut [Packet]) -> usize {
    let mut rejoined = 0;
    for seam in (2 * SECTOR..packets.len().saturating_sub(80)).step_by(SECTOR) {
        if packets[seam - 7..seam].iter().filter(|packet| !agrees(packet)).count() < 2 {
            continue;
        }
        for distance in (SECTOR..=64.min(seam - 7)).step_by(SECTOR) {
            let joined: [Packet; 7] = std::array::from_fn(|k| {
                let (first, second) = (seam - 7 + k, seam - 7 + k + distance);
                std::array::from_fn(|j| packets[if delay(j) < 7 - k { first } else { second }][j])
            });
            if !joined.iter().all(|packet| agrees(packet) && parity::command_agrees(packet)) {
                continue;
            }
            let mended =
                |(k, packet): &(usize, &Packet)| packet[0] == GRAPHICS && !agrees(&packets[seam - 7 + k]);
            let mended = joined.iter().enumerate().filter(mended).count();
            let same = |i: usize| packets[i] == packets[i + distance];
            let differing = (seam - distance..seam - 7).filter(|&i| !same(i)).count();
            if mended < 2 || differing > distance / 8 {
                continue;
            }
            // A steady wipe that got scratched can look much the same. But if this is a second
            // read, the late symbols before the seam belong to the packets one jump earlier.
            let earlier = |i: usize| i.checked_sub(seam - 7).map_or(&packets[i], |k| &joined[k]);
            let strange: usize = (seam - 7..seam)
                .map(|i| {
                    let late = (0..PACKET_LEN).filter(|&j| delay(j) >= seam - i);
                    late.filter(|&j| packets[i][j] != earlier(i - distance)[j]).count()
                })
                .sum();
            if strange > MAX_STRANGE {
                continue;
            }
            // Some discs send everything twice on purpose. Then the copies go on for longer.
            let before = (seam - distance).saturating_sub(24)..seam - distance;
            let after = seam + distance..(seam + distance + 24).min(packets.len() - distance);
            let drawn: Vec<usize> = before.chain(after).filter(|&i| !is_blank(&packets[i])).collect();
            let copies = drawn.iter().filter(|&&i| same(i)).count();
            let on_purpose = copies >= 3 && copies * 2 > drawn.len();

            packets[seam - 7..seam].copy_from_slice(&joined);
            if !on_purpose {
                packets[seam..seam + distance].fill(BLANK);
            }
            rejoined += mended;
            break;
        }
    }
    rejoined
}

/// A place where the drive skipped ahead. The seven packets before it are really fifteen: seven
/// with only their early symbols, one that is gone altogether, and seven with only their late ones.
struct Seam {
    /// The first whole packet after it.
    at: usize,
    found: [Option<(Packet, State)>; Self::PACKETS],
}

impl Seam {
    const PACKETS: usize = 7 + SKIP;

    /// What was received of one of the fifteen, and the chance that each symbol is bad.
    fn received(&self, which: usize, raw: &[Packet]) -> (Packet, [f64; PACKET_LEN]) {
        let chance = |bad| if bad { 1.0 } else { 0.0 };
        let symbols = |bad: &dyn Fn(usize) -> bool| std::array::from_fn(|j| chance(bad(delay(j))));
        match which {
            0..7 => (raw[self.at - 7 + which], symbols(&|delay| delay >= 7 - which)),
            7 => (BLANK, symbols(&|_| true)),
            _ => (raw[self.at - 15 + which], symbols(&|delay| delay < 15 - which)),
        }
    }

    /// Works inward from both sides, as each packet found helps with the next.
    fn mend(
        &mut self,
        raw: &[Packet],
        packets: &[Packet],
        states: &[State],
        style: &Style,
        stop: &dyn Fn() -> bool,
    ) -> Option<()> {
        const MARGIN: usize = 24;
        let known = |i: usize| states.get(i).is_some_and(|state| state.is_known());
        let mut around: Vec<Option<Packet>> = Vec::with_capacity(2 * MARGIN + Self::PACKETS);
        around.extend(
            (0..MARGIN)
                .map(|k| (self.at + k).checked_sub(7 + MARGIN).filter(|&i| known(i)).map(|i| packets[i])),
        );
        around.extend(self.found.iter().map(|found| found.map(|(packet, _)| packet)));
        around.extend((self.at..self.at + MARGIN).map(|i| known(i).then(|| packets[i])));

        for round in 0..8 {
            let mut found_any = false;
            for turn in 0..Self::PACKETS {
                let which = if turn % 2 == 0 { turn / 2 } else { Self::PACKETS - 1 - turn / 2 };
                if self.found[which].is_some() {
                    continue;
                }
                if stop() {
                    return None;
                }
                let place = MARGIN + which;
                let index = self.at - 7 + which.min(7);
                let mut context = Context { index, ..Context::default() };
                let before = (place - 21..place).rev();
                let after = place + 1..(place + 22).min(around.len());
                for side in [before.collect::<Vec<_>>(), after.collect()] {
                    let known = side.into_iter().filter_map(|i| Some((i, around[i].as_ref()?)));
                    for (count, (i, packet)) in known.enumerate() {
                        if count < 4 {
                            context.near += 1;
                            context.near_blank += u32::from(is_blank(packet));
                        }
                        let nearest = if i < place { &mut context.before } else { &mut context.after };
                        if nearest.is_none() && packet[0] == GRAPHICS {
                            *nearest = Some((packet, i.abs_diff(place)));
                        }
                    }
                }
                let (received, bad) = self.received(which, raw);
                let mut search = Search::new(style, &context, &received, bad);
                search.try_shapes();
                let answer = search.answer();
                let lead = if round < 2 { 4.0 } else { 3.0 };
                if answer.lead > lead && answer.over_none > -14.0 {
                    around[place] = Some(answer.packet);
                    self.found[which] = Some((answer.packet, State::Restored));
                    found_any = true;
                }
            }
            if !found_any {
                break;
            }
        }
        Some(())
    }
}

/// Finds where the drive skipped ahead, and marks the packets before each such place.
fn find_seams(raw: &[Packet], states: &mut [State]) -> Vec<Seam> {
    let mut seams = Vec::new();
    for at in (2 * SECTOR..raw.len().saturating_sub(1)).step_by(SECTOR) {
        let before = &states[at - 7..at];
        let damaged = before.iter().filter(|&&state| state != State::Clean).count();
        let lost = before.iter().filter(|&&state| state == State::Lost).count();
        if damaged < 2 {
            continue;
        }
        // At either end, the symbols from the wrong side are few enough for parity to prove it.
        let (Some(first), Some(last)) = (without_delay(&raw[at - 7], 7), without_delay(&raw[at - 1], 0))
        else {
            continue;
        };
        let changed = usize::from(first != raw[at - 7]) + usize::from(last != raw[at - 1]);
        if changed == 0 || (changed == 1 && lost < 2) {
            continue;
        }
        // A scratch can look the same at the ends, but it goes on further, and it seldom ruins
        // everything between.
        let beyond = (at.saturating_sub(14)..at - 7).chain(at..(at + 7).min(raw.len()));
        let beyond = beyond.filter(|&i| states[i] != State::Clean).count();
        let ruined = states[at - 6..at - 1].iter().filter(|&&state| state == State::Lost).count();
        if beyond > 2 || (beyond > 0 && ruined < 3) {
            continue;
        }
        states[at - 7..at].fill(State::Seam);
        let mut found = [None; Seam::PACKETS];
        found[0] = Some((first, State::Repaired));
        found[Seam::PACKETS - 1] = Some((last, State::Repaired));
        seams.push(Seam { at, found });
    }
    seams
}

/// Works out the three symbols with this delay from the others. The parity has one symbol to spare,
/// which shows whether the rest were good.
fn without_delay(packet: &Packet, wrong: usize) -> Option<Packet> {
    let mut symbols = (0..PACKET_LEN).filter(|&j| delay(j) == wrong);
    let symbols: [usize; 3] = std::array::from_fn(|_| symbols.next().unwrap_or(0));
    let x = symbols.map(|symbol| power(PACKET_LEN - 1 - symbol));
    let s = syndromes(packet);
    let mut fixed = *packet;
    for i in 0..3 {
        let (a, b) = (x[(i + 1) % 3], x[(i + 2) % 3]);
        let top = s[2] ^ mul(a ^ b, s[1]) ^ mul(mul(a, b), s[0]);
        fixed[symbols[i]] ^= div(top, mul(x[i] ^ a, x[i] ^ b));
    }
    let sensible = fixed[0] == GRAPHICS || is_blank(&fixed);
    (sensible && agrees(&fixed) && parity::command_agrees(&fixed)).then_some(fixed)
}

/// Puts the song back together, and counts what was done.
fn assemble(
    raw: &[Packet],
    packets: &[Packet],
    states: &[State],
    seams: &[Seam],
    report: &mut Report,
) -> Vec<Packet> {
    let mut song = Vec::with_capacity(packets.len() + SKIP * seams.len());
    let mut add = |song: &mut Vec<Packet>, packet: Packet, state: State| {
        song.push(packet);
        if packet[0] == GRAPHICS {
            report.graphics += 1;
            report.repaired += usize::from(state == State::Repaired);
            report.restored += usize::from(state == State::Restored);
        }
    };
    let mut lost = 0;
    let mut seams = seams.iter().peekable();
    // A mended seam is longer than it was. The blank packets that follow give the time back.
    let mut owed = 0;
    let mut i = 0;
    while i < packets.len() {
        if let Some(seam) = seams.next_if(|seam| seam.at - 7 == i) {
            for found in seam.found {
                lost += usize::from(found.is_none());
                let (packet, state) = found.unwrap_or((BLANK, State::Lost));
                add(&mut song, packet, state);
            }
            owed += SKIP;
            i = seam.at;
            continue;
        }
        let state = states[i];
        if state == State::Lost {
            lost += usize::from(raw[i][0] == GRAPHICS);
            song.push(BLANK);
        } else if owed > 0 && is_blank(&packets[i]) {
            owed -= 1;
        } else {
            // Often the best answer is the one that parity gave.
            let mut by_parity = raw[i];
            let proven = parity::repair(&mut by_parity) != Outcome::Failed && by_parity == packets[i];
            let state = if state == State::Restored && proven { State::Repaired } else { state };
            add(&mut song, packets[i], state);
        }
        i += 1;
    }
    report.lost = lost;
    song
}
