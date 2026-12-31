//! Reads, repairs and draws CD+G karaoke graphics (`.cdg` files). No dependencies.
//!
//! It also reads `.mcg`, a packed form of the same thing that CAVS karaoke software used.
//!
//! A `.cdg` file is a run of 24-byte packets, 300 for each second of music. There are no
//! timestamps and no frames: each packet changes the screen a little, so a packet's place in the
//! file is its time, and the picture is the sum of everything before it.
//!
//! One lost packet can therefore spoil the screen for a whole verse. Each packet carries
//! Reed-Solomon parity that can mend up to two bad symbols, and [`Song`] uses it when a rip still
//! has it. Most players don't. [`Song::restored`] goes further, and works out worse damage from the
//! rest of the song.
//!
//! ```
//! use blaze_cdg::{Alpha, Player, Song, RGBA_LEN};
//! let song = Song::from_bytes(&[0; 24 * 300]);
//! let mut player = Player::new(song);
//! player.seek_seconds(0.5);
//! let mut rgba = vec![0; RGBA_LEN];
//! player.screen().render(&mut rgba, Alpha::Opaque);
//! ```

mod command;
mod letters;
mod lyrics;
mod mcg;
mod pages;
pub mod parity;
mod player;
mod restore;
mod screen;
mod song;
mod title;

pub use command::{Command, Step, Tile};
pub use lyrics::{LyricLine, LyricWord, Lyrics};
pub use pages::Page;
pub use player::Player;
pub use screen::{Alpha, Screen, HEIGHT, RGBA_LEN, WIDTH};
pub use song::{Parity, Report, Song};

/// Packets for each second of music.
pub const PACKETS_PER_SECOND: usize = 300;

/// Bytes in one packet.
pub const PACKET_LEN: usize = 24;

/// One packet, as 24 six-bit symbols. The two high bits of each byte are always clear.
pub type Packet = [u8; PACKET_LEN];
