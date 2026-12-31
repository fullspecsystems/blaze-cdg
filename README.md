# blaze-cdg

Reads, repairs and draws CD+G karaoke graphics (`.cdg` files), in Rust. It has no dependencies and
no unsafe code.

![Three moments from a scratched karaoke song. In the top row, tiles are missing or the wrong colour, and one whole verse has turned green. In the bottom row, almost all of it is repaired.](docs/before-after.png)

*The same scratched file, as most players show it (top) and as this crate does (bottom).*

## It fixes scratched discs

CD+G has no frames. Each packet changes the screen a little, 300 times a second, so one bad packet
can spoil the picture until the next time it's cleared.

The disc has an answer: every packet carries enough Reed-Solomon parity to put right any two bad
symbols out of its 24. Many `.cdg` files still have that parity, but the players and libraries I
looked at ignore it. This crate uses it.

In a sample of 900 rips, 790 still had their parity. Of those, 365 had some damage, and about 94% of
the damaged packets could be repaired exactly. Packets that can't be repaired are dropped, because a
wrong instruction does more harm than a missing one.

If a file's parity was stripped, it plays as it is.

## Use it

It isn't on crates.io yet, so point Cargo here:

```toml
[dependencies]
blaze-cdg = { git = "https://github.com/fullspecsystems/blaze-cdg" }
```

```rust
use blaze_cdg::{Alpha, Player, Song, RGBA_LEN};

let song = Song::from_bytes(&std::fs::read("song.cdg")?);
println!("{:?}", song.report()); // what was damaged, and what was repaired

let mut player = Player::new(song);
let mut rgba = vec![0; RGBA_LEN]; // 300x216, 4 bytes a pixel

// Before each frame, give it the position of your audio.
if player.seek_seconds(audio_position) {
    player.screen().render(&mut rgba, Alpha::Opaque);
}
```

`seek_seconds` goes forward or back to any moment, so pausing and skipping need nothing extra.
`Alpha::FromDisc` keeps the disc's transparency, for drawing over a video. The crate doesn't play
audio or open windows: that's your side of it.

It needs Rust 1.80 or later.

## Command line

```sh
cargo install --git https://github.com/fullspecsystems/blaze-cdg
```

```sh
cdg info *.cdg                       # each file's condition
cdg repair scratched.cdg fixed.cdg   # write a repaired copy
cdg shot song.cdg 73 > shot.ppm      # the picture at 73 seconds
```

To make a video, with the song's audio in `song.mp3`:

```sh
cdg frames song.cdg 30 | ffmpeg -f rawvideo -pix_fmt rgba -s 300x216 -r 30 -i - -i song.mp3 \
  -vf scale=1200:864:flags=neighbor,format=yuv420p song.mp4
```

Add `--raw` to `shot` or `frames` to see a file without the repairs. There's a song to try it on in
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

- It repairs only what the parity can prove. It doesn't guess at worse damage, or at damage in files
  with no parity.
- It doesn't read zipped songs, or raw subcode straight from a disc.
- It doesn't write new karaoke songs, though `parity::encode` does the fiddly part.

## Licence

[MIT](LICENSE). The demo song's words and artwork are © JD Lien and aren't covered by it.

This was made for [Blaze Viewer](https://blazeviewer.app).
