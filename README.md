# blaze-cdg

Reads, repairs and draws CD+G karaoke graphics (`.cdg` files), in Rust, and reads the lyrics off them.
It has no dependencies and no unsafe code.

![Three moments from a scratched karaoke song. In the top row, tiles are missing or the wrong colour, and one whole verse has turned green. In the bottom row, almost all of it is repaired.](docs/before-after.png)

*The same scratched file, as most players show it (top) and as this crate does (bottom).*

## It fixes scratched discs

CD+G has no frames. Each packet changes the screen a little, 300 times a second, so one bad packet
can spoil the picture until the next time it's cleared.

The disc has an answer: every packet carries enough Reed-Solomon parity to put right any two bad
symbols out of its 24. Many `.cdg` files still have that parity, but the players and libraries I
looked at ignore it. This crate uses it.

In a sample of 900 rips, 790 still had their parity. Of those, 368 had some damage, and all but 42 of
them could be repaired completely. If a file's parity was stripped, it plays as it is.

## Then it goes further

Some packets have more than two bad symbols, which is more than the parity can fix. `Song::restored`
works many of them out anyway:

- **Bad scratches.** A disc spreads each packet out and mixes it with its neighbours. Put back in
  disc order, the damage forms streaks, which shows which symbols to doubt. Of all the packets that
  agree with the parity, one usually fits the streaks and the rest of the song far better than any
  other.
- **Lost places.** Some drives lost their place between two reads, and went back or skipped ahead by
  eight packets. If it went back, nothing is missing, and the two reads are joined and the repeat
  removed. If it skipped, much of the gap can be worked out from both sides.

To test this, I scratched 24 undamaged songs and compared the results with the originals:

| Bad symbols in a packet | Right | Wrong | Left out |
| ----------------------- | ----: | ----: | -------: |
| 1 or 2                  |  3605 |     0 |        0 |
| 3                       |  1046 |     0 |       31 |
| 4                       |   679 |     0 |       42 |
| 5                       |   408 |     1 |      141 |
| 6                       |   254 |     1 |      165 |
| 7 or more               |   224 |     2 |      959 |

It's still a guess, if a careful one. If no answer is a clear winner, the packet is left out, because
a wrong instruction does more harm than a missing one.

## Use it

It isn't on crates.io yet, so point Cargo here:

```toml
[dependencies]
blaze-cdg = { git = "https://github.com/fullspecsystems/blaze-cdg" }
```

```rust
use blaze_cdg::{Alpha, Player, Song, RGBA_LEN};

let mut song = Song::from_bytes(&std::fs::read("song.cdg")?);
if let Some(better) = song.restored(|| false) {
    song = better; // there was damage that parity alone couldn't fix
}
println!("{:?}", song.report()); // what was damaged, and what was repaired

let mut player = Player::new(song);
let mut rgba = vec![0; RGBA_LEN]; // 300x216, 4 bytes a pixel

// Before each frame, give it the position of your audio.
if player.seek_seconds(audio_position) {
    player.screen().render(&mut rgba, Alpha::Opaque);
}
```

`seek_seconds` goes forward or back to any moment, so pausing and skipping need nothing extra.

`from_bytes` is quick. `restored` takes a few milliseconds for most songs, but can take a few seconds
for a very bad rip, so a player should show the song first and do this in the background. The closure
is asked often whether to give up.

`Song::title_seconds` finds a moment when the title card is showing, for a thumbnail.
`Alpha::FromDisc` keeps the disc's transparency, for drawing over a video. The crate doesn't play
audio or open windows: that's your side of it.

## Lyrics as text

The words on a disc are only pictures, but this can read them, and it knows when each one is sung:

```rust
let lyrics = song.lyrics();
for line in &lyrics.lines {
    println!("{:.2} {}", line.start(), line.text()); // each word has its own times too
}
```

There's no OCR in it. Karaoke companies used a few fonts, and a letter is the same pixels every time,
so it looks each one up in a 50 KB table of shapes. The time comes from the moment a word starts to
change colour. Titles and credits stay out, because nobody sings them.

I taught the table with the text reader in macOS, and compared the two on 56 random songs that weren't
used for that. They agreed on 94% of the words, and on 99% in the middle song. Some of the rest are the
other reader's mistakes. A whole song takes about a tenth of a second or less.

**It can't read a font it hasn't seen.** `share_read` says how much of the lyrics it could read. One of
those 56 songs got 0, and so does the demo song, whose font isn't from a karaoke disc. A letter it
doesn't know is a `□`. Below about 0.95, a text reader (OCR) is the better choice, and `Song::pages`
prepares the screens for one:

```rust
for page in song.pages() {
    page.screen().render(&mut rgba, Alpha::Opaque);
    for line in read_text(&rgba) { // your OCR: some text, and where it is in the picture
        if page.is_new(line.x.clone(), line.y.clone()) {
            if let Some(seconds) = page.sung_seconds(line.x, line.y) {
                println!("{seconds:.2} {}", line.text);
            }
        }
    }
}
```

- **Lines come once.** Discs often replace one line at a time, so a line can be on several pages.
- **It times single words too.** Ask with a word's box instead of the line's.
- **Pages can overlap in time,** so sort the lines by when they're sung.

Enlarging the picture three times before reading it works well. With the text reader in macOS, that got
all 302 words of the demo song, and the lines' times were within a tenth of a second.

It needs Rust 1.80 or later.

## Command line

```sh
cargo install --git https://github.com/fullspecsystems/blaze-cdg
```

```sh
cdg info *.cdg                       # each file's condition
cdg repair scratched.cdg fixed.cdg   # write a repaired copy
cdg shot song.cdg 73 > shot.ppm      # the picture at 73 seconds
cdg shot song.cdg > title.ppm        # the title card
cdg lyrics song.cdg > song.lrc       # the words, with their times
cdg pages song.cdg folder            # each screen of words
```

To make a video, with the song's audio in `song.mp3`:

```sh
cdg frames song.cdg 30 | ffmpeg -f rawvideo -pix_fmt rgba -s 300x216 -r 30 -i - -i song.mp3 \
  -vf scale=1200:864:flags=neighbor,format=yuv420p song.mp4
```

Add `--raw` to see a file without the repairs, or `--parity-only` for just those that the parity
proves. There's a song to try it on in
[`demo`](demo).

## Differences from FFmpeg

I compared 287 moments from 48 undamaged songs with FFmpeg's decoder, and the picture inside the
border was identical in all of them. These differences are on purpose:

- **Border:** it's always one solid colour. Discs keep tiles behind it, ready to scroll in, and
  FFmpeg shows them.
- **Smooth scrolling:** a sideways scroll moves steadily in one direction. FFmpeg moves the picture
  the wrong way between whole-tile steps, so it jumps back at each one.
- **Clears:** discs send each clear several times in case some are lost. Any copy works here, but
  FFmpeg waits for the first one.

## CAVS `.mcg` files

CAVS karaoke software used its own packed form of CD+G. `Song::from_bytes` reads it too, and
`cdg repair song.mcg song.cdg` converts it. The format is described in [`src/mcg.rs`](src/mcg.rs).

I've only had one real `.mcg` song to test with. It plays correctly, but it doesn't use scrolling or
border colours, so those are untested on a real file. If you have more, I'd like to hear how they do.

## Limits

- It can't repair files with no parity.
- Where a drive skipped ahead, a few stray pieces can stay on screen until the next clear.
- It doesn't read zipped songs, or raw subcode straight from a disc.
- It doesn't write new karaoke songs, though `parity::encode` does the fiddly part.

## Licence

[MIT](LICENSE). The demo song's words and artwork are © JD Lien and aren't covered by it.

This was made for [Blaze Viewer](https://blazeviewer.app).
