# Changelog

## 0.4.2 - 2026-12-31

- `Song::title_seconds` is about ten times faster, and `Song::pages` no longer slows down on songs that
  change the palette all the time. They find the same things as before.

## 0.4.1 - 2026-12-31

- `Song::title_seconds` finds short titles in thin letters, and never looks past the first singing.
  Before, about one song in 23 got a screen of lyrics instead.

## 0.4.0 - 2026-12-31

- `Song::lyrics` reads the words and when each is sung, by looking up the shapes of the letters. It
  knows the common karaoke fonts, and `Lyrics::share_read` says how much it could read.
- `cdg lyrics` writes them as an `.lrc` file.
- `Page::sung_seconds` and `Page::is_new` work with boxes that fit the letters tightly.

## 0.3.0 - 2026-12-31

- `Song::pages` finds each finished screen of words, for reading the lyrics as text. Each `Page` says
  which lines are new, and when a line or a word is sung.
- `cdg pages` writes those screens as pictures.

## 0.2.0 - 2026-12-31

- `Song::restored` works out damage that parity alone can't: packets with more than two bad symbols,
  and places where the drive lost its place. `Report::restored` counts them.
- `Song::title_seconds` finds the title card.
- Fewer wrong repairs: a repair must now agree with the command's own parity too.
- `cdg` uses all of this unless you add `--parity-only` or `--raw`. `cdg shot` with no time picks the
  title card, and `cdg info` has a new `restored` column.

## 0.1.0 - 2026-12-31

First version.

- Reads and draws `.cdg` files, and jumps to any moment.
- Repairs scratched rips from the disc's own Reed-Solomon parity.
- Reads CAVS `.mcg` files.
- `cdg`, a small command-line tool: `info`, `shot`, `frames` and `repair`.
