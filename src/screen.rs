use crate::{Command, Step, Tile};
use std::collections::BTreeMap;

/// Picture width in pixels, with the border.
pub const WIDTH: usize = 300;
/// Picture height in pixels, with the border.
pub const HEIGHT: usize = 216;
/// Bytes that [`Screen::render`] fills.
pub const RGBA_LEN: usize = WIDTH * HEIGHT * 4;

const TILE_WIDTH: usize = 6;
const TILE_HEIGHT: usize = 12;

/// Copies of one clear are sent close together. A later one is a new clear.
const CLEAR_BURST: usize = 60;

/// What to do with the transparency a disc asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alpha {
    /// Ignore it. Every pixel is solid.
    Opaque,
    /// Follow the disc, for drawing over a video or picture. Alpha isn't premultiplied.
    FromDisc,
}

/// The picture at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    /// A palette entry for each pixel, border included.
    pixels: Vec<u8>,
    /// Colours as 0xRGB.
    palette: [u16; 16],
    alpha: [u8; 16],
    border: u8,
    offset: (u8, u8),
    /// The last clear: its colour, its repeat number and its packet.
    last_clear: Option<(u8, u8, usize)>,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            pixels: vec![0; WIDTH * HEIGHT],
            palette: [0; 16],
            alpha: [255; 16],
            border: 0,
            offset: (0, 0),
            last_clear: None,
        }
    }
}

impl Screen {
    /// Carries out one command. `packet` is its place in the song. Returns whether the picture may
    /// have changed.
    pub fn apply(&mut self, packet: usize, command: &Command) -> bool {
        match *command {
            Command::Clear { color, repeat } => return self.clear(packet, color, repeat),
            Command::Border { color } => self.border = color,
            Command::Draw(ref tile) => self.tile(tile, |_, new| new),
            Command::Xor(ref tile) => self.tile(tile, |old, new| old ^ new),
            Command::Scroll { fill, across, down, offset } => {
                self.offset = offset;
                self.shift(fill, across, down);
            }
            Command::Transparency(levels) => self.alpha = levels.map(|level| 255 - level.min(63) * 4),
            Command::Palette { first, colors } => {
                let first = usize::from(first & 8);
                self.palette[first..first + 8].copy_from_slice(&colors);
            }
        }
        true
    }

    /// Clears once for each burst of copies. Waiting for copy 0, as some players do, misses the
    /// clear when that copy is the one that was lost.
    fn clear(&mut self, packet: usize, color: u8, repeat: u8) -> bool {
        let is_copy = self.last_clear.is_some_and(|(last_color, last_repeat, last_packet)| {
            color == last_color && repeat >= last_repeat && repeat > 0 && packet - last_packet < CLEAR_BURST
        });
        self.last_clear = Some((color, repeat, packet));
        if !is_copy {
            self.pixels.fill(color);
            self.border = color;
        }
        !is_copy
    }

    fn tile(&mut self, tile: &Tile, blend: impl Fn(u8, u8) -> u8) {
        let left = usize::from(tile.column) * TILE_WIDTH;
        let top = usize::from(tile.row) * TILE_HEIGHT;
        for (y, line) in tile.lines.iter().enumerate() {
            let start = (top + y) * WIDTH + left;
            for (x, pixel) in self.pixels[start..start + TILE_WIDTH].iter_mut().enumerate() {
                *pixel = blend(*pixel, tile.colors[usize::from(line >> (5 - x) & 1)]);
            }
        }
    }

    fn shift(&mut self, fill: Option<u8>, across: Step, down: Step) {
        match down {
            Step::None => {}
            Step::Forward => {
                self.pixels.rotate_right(TILE_HEIGHT * WIDTH);
                if let Some(color) = fill {
                    self.pixels[..TILE_HEIGHT * WIDTH].fill(color);
                }
            }
            Step::Back => {
                self.pixels.rotate_left(TILE_HEIGHT * WIDTH);
                if let Some(color) = fill {
                    self.pixels[(HEIGHT - TILE_HEIGHT) * WIDTH..].fill(color);
                }
            }
        }
        for line in self.pixels.chunks_exact_mut(WIDTH) {
            match across {
                Step::None => return,
                Step::Forward => {
                    line.rotate_right(TILE_WIDTH);
                    if let Some(color) = fill {
                        line[..TILE_WIDTH].fill(color);
                    }
                }
                Step::Back => {
                    line.rotate_left(TILE_WIDTH);
                    if let Some(color) = fill {
                        line[WIDTH - TILE_WIDTH..].fill(color);
                    }
                }
            }
        }
    }

    /// The palette entry showing at a pixel. The border is always one solid colour: discs keep
    /// tiles behind it, ready to scroll in, and some leave junk there.
    fn showing(&self, x: usize, y: usize) -> u8 {
        let inside =
            (TILE_WIDTH..WIDTH - TILE_WIDTH).contains(&x) && (TILE_HEIGHT..HEIGHT - TILE_HEIGHT).contains(&y);
        if inside {
            let (across, down) = (usize::from(self.offset.0), usize::from(self.offset.1));
            self.pixels[(y + down) * WIDTH + x + across]
        } else {
            self.border
        }
    }

    /// Pixels the picture is shifted left and up.
    pub(crate) fn offset(&self) -> (usize, usize) {
        (usize::from(self.offset.0), usize::from(self.offset.1))
    }

    /// The colours in the place where a tile goes, as 0xRGB.
    pub(crate) fn tile_colors(&self, tile: &Tile) -> [u16; TILE_WIDTH * TILE_HEIGHT] {
        let start = usize::from(tile.row) * TILE_HEIGHT * WIDTH + usize::from(tile.column) * TILE_WIDTH;
        std::array::from_fn(|i| {
            self.palette[usize::from(self.pixels[start + i / TILE_WIDTH * WIDTH + i % TILE_WIDTH])]
        })
    }

    /// The palette entries showing inside the border, a row at a time, with where each row starts in
    /// the picture. It's much faster than asking for each pixel.
    fn rows(&self) -> impl Iterator<Item = (usize, &[u8])> {
        let (across, down) = self.offset();
        (TILE_HEIGHT..HEIGHT - TILE_HEIGHT).map(move |y| {
            let start = (y + down) * WIDTH + TILE_WIDTH + across;
            (y * WIDTH + TILE_WIDTH, &self.pixels[start..start + WIDTH - 2 * TILE_WIDTH])
        })
    }

    /// How many pixels show each palette entry, leaving out the border.
    pub(crate) fn entry_counts(&self) -> [u32; 16] {
        let mut counts = [0; 16];
        for (_, row) in self.rows() {
            for &entry in row {
                counts[usize::from(entry)] += 1;
            }
        }
        counts
    }

    /// The colour that fills most of the picture, as 0xRGB, given its [`Self::entry_counts`].
    pub(crate) fn commonest_color(&self, counts: &[u32; 16]) -> u16 {
        self.palette.into_iter().max_by_key(|&color| self.total(counts, color)).unwrap_or(0)
    }

    /// How many pixels are this colour. Two palette entries can be the same one.
    fn total(&self, counts: &[u32; 16], color: u16) -> u32 {
        counts.iter().zip(self.palette).filter(|&(_, other)| other == color).map(|(count, _)| count).sum()
    }

    /// How much of the picture, border included, isn't its commonest colour.
    pub(crate) fn filled(&self) -> f64 {
        const INSIDE: usize = (WIDTH - 2 * TILE_WIDTH) * (HEIGHT - 2 * TILE_HEIGHT);
        let mut counts = self.entry_counts();
        counts[usize::from(self.border)] += (WIDTH * HEIGHT - INSIDE) as u32;
        let commonest = self.palette.iter().map(|&color| self.total(&counts, color)).max().unwrap_or(0);
        1.0 - f64::from(commonest) / (WIDTH * HEIGHT) as f64
    }

    /// Numbers the colours from the commonest, which is 0, and gives each pixel's number.
    pub(crate) fn color_numbers(&self) -> Vec<u8> {
        let shown: Vec<u16> = (0..WIDTH * HEIGHT)
            .map(|i| self.palette[usize::from(self.showing(i % WIDTH, i / WIDTH))])
            .collect();
        let mut counts: BTreeMap<u16, u32> = BTreeMap::new();
        for &color in &shown {
            *counts.entry(color).or_default() += 1;
        }
        let mut order: Vec<(u32, u16)> = counts.into_iter().map(|(color, count)| (count, color)).collect();
        order.sort_unstable_by(|a, b| b.cmp(a));
        let number = |color| order.iter().position(|&(_, other)| other == color).unwrap_or(0) as u8;
        let numbers: BTreeMap<u16, u8> = order.iter().map(|&(_, color)| (color, number(color))).collect();
        shown.iter().map(|color| numbers[color]).collect()
    }

    /// Marks each pixel that isn't the background colour, leaving out the border.
    pub(crate) fn ink(&self, background: u16, ink: &mut [bool]) {
        let is_ink = self.palette.map(|color| color != background);
        ink.fill(false);
        for (start, row) in self.rows() {
            for (ink, &entry) in ink[start..].iter_mut().zip(row) {
                *ink = is_ink[usize::from(entry)];
            }
        }
    }

    /// Draws the picture as 8-bit RGBA, row by row from the top left.
    ///
    /// # Panics
    ///
    /// If `rgba` isn't exactly [`RGBA_LEN`] bytes.
    pub fn render(&self, rgba: &mut [u8], alpha: Alpha) {
        assert_eq!(rgba.len(), RGBA_LEN, "the picture is {WIDTH}x{HEIGHT} RGBA");
        let colors: [[u8; 4]; 16] = std::array::from_fn(|i| {
            let color = self.palette[i];
            let channel = |shift: u32| (color >> shift & 15) as u8 * 17;
            let opacity = if alpha == Alpha::Opaque { 255 } else { self.alpha[i] };
            [channel(8), channel(4), channel(0), opacity]
        });
        for pixel in rgba.chunks_exact_mut(4) {
            pixel.copy_from_slice(&colors[usize::from(self.border)]);
        }
        for (start, row) in self.rows() {
            for (pixel, &entry) in rgba[start * 4..].chunks_exact_mut(4).zip(row) {
                pixel.copy_from_slice(&colors[usize::from(entry)]);
            }
        }
    }
}
