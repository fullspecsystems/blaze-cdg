use crate::Packet;

/// The command number that marks a packet as graphics.
pub(crate) const GRAPHICS: u8 = 9;

/// Which way a scroll moves the picture, by one whole tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// It stays where it is.
    None,
    /// Right, or down.
    Forward,
    /// Left, or up.
    Back,
}

/// A 6x12 block of pixels in two colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    /// 0 to 17, from the top.
    pub row: u8,
    /// 0 to 49, from the left.
    pub column: u8,
    /// The palette entries for a 0 bit and a 1 bit.
    pub colors: [u8; 2],
    /// One byte for each line. Bit 5 is the leftmost pixel.
    pub lines: [u8; 12],
}

/// One drawing instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Fill the screen with a colour. Discs send this up to 16 times or more in a row, numbered by
    /// `repeat`, in case some copies are lost.
    Clear {
        /// Palette entry.
        color: u8,
        /// Which copy this is.
        repeat: u8,
    },
    /// Fill the border with a colour.
    Border {
        /// Palette entry.
        color: u8,
    },
    /// Draw a tile over what's there.
    Draw(Tile),
    /// XOR a tile's palette entries with what's there. This is how words change colour as they're
    /// sung.
    Xor(Tile),
    /// Move the picture.
    Scroll {
        /// The colour for the space left behind, or `None` to wrap around.
        fill: Option<u8>,
        /// Whole-tile move across.
        across: Step,
        /// Whole-tile move down.
        down: Step,
        /// Pixels the picture is shifted left and up, on top of the whole-tile moves.
        offset: (u8, u8),
    },
    /// How see-through each palette entry is, from 0 (solid) to 63 (clear).
    Transparency([u8; 16]),
    /// Set eight palette entries, starting from `first` (0 or 8). Colours are 0xRGB.
    Palette {
        /// The first entry to set.
        first: u8,
        /// The new colours.
        colors: [u16; 8],
    },
}

impl Command {
    /// Reads a packet. Returns `None` if it isn't graphics, or if it can't be drawn.
    pub fn parse(packet: &Packet) -> Option<Self> {
        if packet[0] != GRAPHICS {
            return None;
        }
        let data = &packet[4..20];
        let step = |value: u8| match value >> 4 {
            1 => Step::Forward,
            2 => Step::Back,
            _ => Step::None,
        };
        let palette = |first| Self::Palette {
            first,
            colors: std::array::from_fn(|i| {
                (u16::from(data[2 * i]) << 6 | u16::from(data[2 * i + 1])) & 0xFFF
            }),
        };
        Some(match packet[1] {
            1 => Self::Clear { color: data[0] & 15, repeat: data[1] & 15 },
            2 => Self::Border { color: data[0] & 15 },
            6 => Self::Draw(tile(data)?),
            38 => Self::Xor(tile(data)?),
            instruction @ (20 | 24) => Self::Scroll {
                fill: (instruction == 20).then_some(data[0] & 15),
                across: step(data[1]),
                down: step(data[2]),
                offset: ((data[1] & 7).min(5), (data[2] & 15).min(11)),
            },
            28 => Self::Transparency(std::array::from_fn(|i| data[i])),
            30 => palette(0),
            31 => palette(8),
            _ => return None,
        })
    }
}

fn tile(data: &[u8]) -> Option<Tile> {
    let (row, column) = (data[2] & 31, data[3]);
    (row < 18 && column < 50).then(|| Tile {
        row,
        column,
        colors: [data[0] & 15, data[1] & 15],
        lines: std::array::from_fn(|i| data[4 + i]),
    })
}
