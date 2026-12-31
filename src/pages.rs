//! Finds the screens of words, for reading them as text.

use crate::{Command, Packet, Screen, Step, HEIGHT, PACKETS_PER_SECOND, WIDTH};
use std::ops::Range;

/// Packets between looks at the screen: a quarter of a second.
const LOOK: usize = PACKETS_PER_SECOND / 4;
/// A screen is finished once this many looks in a row found nothing drawn or wiped.
const STILL: usize = 2;
/// Pixels that may come or go without it counting: less than two letters.
const SPECK: usize = 60;
/// Letters are often drawn in a few passes. A colour change this soon after is part of that.
const PASSES: usize = PACKETS_PER_SECOND / 4;

const COLUMNS: usize = 50;
const ROWS: usize = 18;
const TILE_WIDTH: usize = WIDTH / COLUMNS;
const TILE_HEIGHT: usize = HEIGHT / ROWS;

/// A finished screen, usually a few lines of lyrics. [`Song::pages`](crate::Song::pages) finds
/// them.
#[derive(Clone, Debug)]
pub struct Page {
    seconds: f64,
    /// When the page before this one was finished, in packets.
    previous: usize,
    screen: Screen,
    tiles: Vec<Times>,
}

/// When something happened to one tile's lettering, in packets.
#[derive(Clone, Copy, Debug, Default)]
struct Times {
    drawn: usize,
    /// For each column of pixels, when it last changed colour.
    sung: [Option<usize>; TILE_WIDTH],
}

impl Times {
    fn is_sung(&self) -> bool {
        self.sung.iter().any(Option::is_some)
    }
}

impl Page {
    /// When the page was finished.
    pub fn seconds(&self) -> f64 {
        self.seconds
    }

    /// The picture. It's from the last moment before anything on it was wiped, so some or all of
    /// the words may have changed colour.
    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    /// Whether the words in a part of the picture are new since the page before.
    ///
    /// Many discs replace one line at a time, so the same line can be on several pages. This is
    /// true only for the first. A line that's wiped and drawn again, as a chorus is, is new again.
    pub fn is_new(&self, x: Range<usize>, y: Range<usize>) -> bool {
        self.columns_in(x, y).any(|(times, _)| times.drawn > self.previous)
    }

    /// When the words in a part of the picture begin to change colour, which is when to sing them.
    /// Gives nothing if they never do, as on a title card.
    ///
    /// It works for a line, a word or a single column of pixels. The time is right even if it's
    /// after this page.
    pub fn sung_seconds(&self, x: Range<usize>, y: Range<usize>) -> Option<f64> {
        self.columns_in(x, y).filter_map(|(times, column)| times.sung[column]).min().map(seconds)
    }

    /// When the words in a part of the picture start and finish changing colour.
    pub(crate) fn sung_between(&self, x: Range<usize>, y: Range<usize>) -> Option<(f64, f64)> {
        let mut times = self.columns_in(x, y).filter_map(|(times, column)| times.sung[column]);
        let first = times.next()?;
        let (start, end) = times.fold((first, first), |(start, end), time| (start.min(time), end.max(time)));
        Some((seconds(start), seconds(end)))
    }

    /// Whether anything on it is sung.
    pub(crate) fn is_sung(&self) -> bool {
        self.tiles.iter().any(Times::is_sung)
    }

    /// The middles of the tiles with lettering that's new since the page before. With `sung`, only
    /// those that are sung.
    pub(crate) fn new_tiles(&self, sung: bool) -> impl Iterator<Item = (i32, i32)> + '_ {
        let (across, down) = self.screen.offset();
        self.tiles
            .iter()
            .enumerate()
            .filter(move |(_, times)| times.drawn > self.previous && (!sung || times.is_sung()))
            .map(move |(i, _)| {
                let x = i % COLUMNS * TILE_WIDTH + TILE_WIDTH / 2;
                let y = i / COLUMNS * TILE_HEIGHT + TILE_HEIGHT / 2;
                (x as i32 - across as i32, y as i32 - down as i32)
            })
    }

    /// The columns of pixels in this part of the picture. A row of tiles counts if half of it is in
    /// there, or if it makes up half of what is.
    fn columns_in(&self, x: Range<usize>, y: Range<usize>) -> impl Iterator<Item = (&Times, usize)> {
        let (across, down) = self.screen.offset();
        let columns = x.start.saturating_add(across)..x.end.saturating_add(across).min(WIDTH);
        let (top, bottom) = (y.start.saturating_add(down), y.end.saturating_add(down));
        let enough = bottom.saturating_sub(top).clamp(1, TILE_HEIGHT);
        let rows = (0..ROWS).filter(move |row| {
            let overlap = bottom.min((row + 1) * TILE_HEIGHT).saturating_sub(top.max(row * TILE_HEIGHT));
            overlap * 2 >= enough
        });
        rows.flat_map(move |row| {
            let tiles = &self.tiles[row * COLUMNS..][..COLUMNS];
            columns.clone().map(move |x| (&tiles[x / TILE_WIDTH], x % TILE_WIDTH))
        })
    }
}

fn seconds(packet: usize) -> f64 {
    packet as f64 / PACKETS_PER_SECOND as f64
}

/// A page before the end of the song, when it isn't yet known when its words are sung.
struct Draft {
    finished: usize,
    screen: Screen,
    lettering: Vec<usize>,
}

pub fn find(packets: &[Packet]) -> Vec<Page> {
    let mut lettering = Lettering::default();
    let mut drafts: Vec<Draft> = Vec::new();
    let mut best: Option<Draft> = None;
    let (mut now, mut last) = (vec![false; WIDTH * HEIGHT], vec![false; WIDTH * HEIGHT]);
    let mut waiting = false;
    let mut still = 0;
    let mut changed_at = 0;
    for (look, chunk) in packets.chunks(LOOK).enumerate() {
        let mut changed = false;
        for (i, packet) in chunk.iter().enumerate() {
            if let Some(command) = Command::parse(packet) {
                changed |= lettering.apply(look * LOOK + i, &command);
            }
        }
        let (mut gone, mut new) = (0, 0);
        if changed {
            lettering.find_background();
            lettering.screen.ink(lettering.background, &mut now);
            for (&now, &last) in now.iter().zip(&last) {
                gone += usize::from(last && !now);
                new += usize::from(now && !last);
            }
            std::mem::swap(&mut now, &mut last);
            // The same words may have been wiped and drawn again since the last look.
            gone = gone.max(std::mem::take(&mut lettering.gone));
            new = new.max(std::mem::take(&mut lettering.new));
        }
        if gone > SPECK && waiting && best.is_some() {
            drafts.extend(best.take());
            waiting = false;
        }
        waiting |= new > SPECK;
        if gone + new > SPECK / 4 {
            still = 0;
            changed_at = look * LOOK + chunk.len();
        } else {
            still += 1;
        }
        if waiting && still >= STILL {
            match &mut best {
                Some(best) if !changed && best.finished == changed_at => {}
                best => {
                    *best = Some(Draft {
                        finished: changed_at,
                        screen: lettering.screen.clone(),
                        lettering: lettering.tiles.clone(),
                    });
                }
            }
        }
    }
    drafts.extend(best);
    let times = lettering.times;
    let mut previous = 0;
    drafts
        .into_iter()
        .map(|draft| Page {
            seconds: seconds(draft.finished),
            previous: std::mem::replace(&mut previous, draft.finished),
            screen: draft.screen,
            tiles: draft.lettering.iter().map(|&i| times[i]).collect(),
        })
        .collect()
}

/// Follows what happens to each tile's lettering: anything that isn't the background colour.
struct Lettering {
    screen: Screen,
    /// The background's colour, as 0xRGB.
    background: u16,
    /// How many pixels show each palette entry, until the pixels change. Some discs change the
    /// palette thousands of times a minute, and counting is slow.
    counts: Option<[u32; 16]>,
    /// For each tile, which of `times` its present lettering has.
    tiles: Vec<usize>,
    /// The first is for empty tiles.
    times: Vec<Times>,
    /// Pixels wiped and drawn since these were last set to 0.
    gone: usize,
    new: usize,
}

impl Default for Lettering {
    fn default() -> Self {
        Self {
            screen: Screen::default(),
            background: 0,
            counts: None,
            tiles: vec![0; ROWS * COLUMNS],
            times: vec![Times::default()],
            gone: 0,
            new: 0,
        }
    }
}

impl Lettering {
    fn apply(&mut self, packet: usize, command: &Command) -> bool {
        if !matches!(command, Command::Palette { .. }) {
            self.counts = None;
        }
        if let Command::Draw(tile) | Command::Xor(tile) = command {
            let before = self.screen.tile_colors(tile);
            let changed = self.screen.apply(packet, command);
            let after = self.screen.tile_colors(tile);
            let place = usize::from(tile.row) * COLUMNS + usize::from(tile.column);
            self.compare(packet, place, &before, &after);
            return changed;
        }
        let changed = self.screen.apply(packet, command);
        match command {
            Command::Clear { .. } if changed => {
                self.tiles.fill(0);
                self.find_background();
            }
            Command::Scroll { fill, across, down, .. } => self.scroll(fill.is_some(), *across, *down),
            Command::Palette { .. } => self.find_background(),
            _ => {}
        }
        changed
    }

    fn compare(&mut self, packet: usize, place: usize, before: &[u16], after: &[u16]) {
        let is_ink = |color: &u16| *color != self.background;
        for (before, after) in before.iter().map(is_ink).zip(after.iter().map(is_ink)) {
            self.gone += usize::from(before && !after);
            self.new += usize::from(after && !before);
        }
        if !after.iter().any(is_ink) {
            self.tiles[place] = 0;
        } else if before.iter().map(is_ink).ne(after.iter().map(is_ink)) {
            self.tiles[place] = self.times.len();
            self.times.push(Times { drawn: packet, sung: [None; TILE_WIDTH] });
        } else if before != after && self.tiles[place] > 0 {
            let times = &mut self.times[self.tiles[place]];
            if packet > times.drawn + PASSES {
                for (i, (before, after)) in before.iter().zip(after).enumerate() {
                    if before != after {
                        times.sung[i % TILE_WIDTH] = Some(packet);
                    }
                }
            }
        }
    }

    fn scroll(&mut self, fill: bool, across: Step, down: Step) {
        let shift = |tiles: &mut [usize], step: Step, by: usize| match step {
            Step::None => {}
            Step::Forward => {
                tiles.rotate_right(by);
                if fill {
                    tiles[..by].fill(0);
                }
            }
            Step::Back => {
                tiles.rotate_left(by);
                if fill {
                    let kept = tiles.len() - by;
                    tiles[kept..].fill(0);
                }
            }
        };
        shift(&mut self.tiles, down, COLUMNS);
        for row in self.tiles.chunks_exact_mut(COLUMNS) {
            shift(row, across, 1);
        }
    }

    fn find_background(&mut self) {
        let counts = self.counts.get_or_insert_with(|| self.screen.entry_counts());
        self.background = self.screen.commonest_color(counts);
    }
}
