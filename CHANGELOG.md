# Changelog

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
