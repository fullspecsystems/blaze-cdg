use crate::{Command, Screen, Song, PACKETS_PER_SECOND};

/// Packets between saved screens: 10 seconds.
const SAVE_EVERY: usize = 10 * PACKETS_PER_SECOND;

/// Plays a song's graphics, and can jump to any moment.
///
/// It saves the screen every 10 seconds up front (about 65 KB each), so a jump replays 10 seconds
/// of packets at most.
#[derive(Clone, Debug)]
pub struct Player {
    song: Song,
    screen: Screen,
    /// How many packets have been played.
    position: usize,
    /// `saved[i]` is the screen after `i * SAVE_EVERY` packets.
    saved: Vec<Screen>,
}

impl Player {
    /// Gets a song ready to play from the start.
    pub fn new(song: Song) -> Self {
        let mut screen = Screen::default();
        let mut saved = vec![screen.clone()];
        for (i, packet) in song.packets().iter().enumerate() {
            if let Some(command) = Command::parse(packet) {
                screen.apply(i, &command);
            }
            if (i + 1) % SAVE_EVERY == 0 {
                saved.push(screen.clone());
            }
        }
        Self { song, screen: Screen::default(), position: 0, saved }
    }

    /// Goes to a moment in the audio, forward or back. Call it before each frame with the audio's
    /// position. Returns whether the picture may have changed.
    pub fn seek_seconds(&mut self, seconds: f64) -> bool {
        // A float cast saturates, so negative, huge and NaN times are all safe.
        self.seek((seconds * PACKETS_PER_SECOND as f64) as usize)
    }

    /// Goes to the point where this many packets have been played.
    pub fn seek(&mut self, packets: usize) -> bool {
        let target = packets.min(self.song.packets().len());
        let mut changed = false;
        if target < self.position || target - self.position > SAVE_EVERY {
            let save = target / SAVE_EVERY;
            self.screen.clone_from(&self.saved[save]);
            self.position = save * SAVE_EVERY;
            changed = true;
        }
        for i in self.position..target {
            if let Some(command) = Command::parse(&self.song.packets()[i]) {
                changed |= self.screen.apply(i, &command);
            }
        }
        self.position = target;
        changed
    }

    /// The picture now.
    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    /// The song being played.
    pub fn song(&self) -> &Song {
        &self.song
    }

    /// The length of the graphics in seconds. The audio may be a little longer or shorter.
    pub fn duration_seconds(&self) -> f64 {
        self.song.packets().len() as f64 / PACKETS_PER_SECOND as f64
    }
}
