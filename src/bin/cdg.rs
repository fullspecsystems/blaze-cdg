//! A small tool for trying the library on real files. Run it with no arguments for help.

use blaze_cdg::{Alpha, Player, Song, HEIGHT, RGBA_LEN, WIDTH};
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};

const HELP: &str = "\
cdg info FILE...                 Show each file's condition, tab-separated
cdg shot [--raw] FILE SECONDS    Write the picture at one moment to stdout, as PPM
cdg frames [--raw] FILE FPS      Write every frame to stdout, as raw RGBA (300x216)
cdg repair FILE NEW-FILE         Write a repaired .cdg, or turn an .mcg into one (never over
                                 an existing file)

--raw plays the file without repairing it.";

fn main() -> Result<(), Box<dyn Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let raw = args.iter().any(|arg| arg == "--raw");
    args.retain(|arg| arg != "--raw");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut out = BufWriter::new(io::stdout().lock());
    match args[..] {
        ["info", ref files @ ..] if !files.is_empty() => {
            writeln!(out, "parity\tgraphics\trepaired\tlost\tseconds\tfile")?;
            for file in files {
                let player = open(file, false)?;
                let r = player.song().report();
                let seconds = player.duration_seconds();
                writeln!(
                    out,
                    "{:?}\t{}\t{}\t{}\t{seconds:.1}\t{file}",
                    r.parity, r.graphics, r.repaired, r.lost
                )?;
            }
        }
        ["shot", file, seconds] => {
            let mut player = open(file, raw)?;
            player.seek_seconds(seconds.parse()?);
            let mut rgba = vec![0; RGBA_LEN];
            player.screen().render(&mut rgba, Alpha::Opaque);
            writeln!(out, "P6 {WIDTH} {HEIGHT} 255")?;
            for pixel in rgba.chunks_exact(4) {
                out.write_all(&pixel[..3])?;
            }
        }
        ["frames", file, fps] => {
            let fps: u32 = fps.parse()?;
            if fps == 0 {
                return Err("FPS must be at least 1".into());
            }
            let mut player = open(file, raw)?;
            let mut rgba = vec![0; RGBA_LEN];
            let count = (player.duration_seconds() * f64::from(fps)).ceil() as u64;
            for frame in 0..count {
                if player.seek_seconds(frame as f64 / f64::from(fps)) || frame == 0 {
                    player.screen().render(&mut rgba, Alpha::Opaque);
                }
                out.write_all(&rgba)?;
            }
        }
        ["repair", file, new_file] => {
            let song = Song::from_bytes(&fs::read(file)?);
            File::create_new(new_file)?.write_all(&song.to_bytes())?;
            writeln!(out, "{:?}", song.report())?;
        }
        _ => return Err(HELP.into()),
    }
    out.flush()?;
    Ok(())
}

fn open(file: &str, raw: bool) -> Result<Player, Box<dyn Error>> {
    let bytes = fs::read(file).map_err(|error| format!("{file}: {error}"))?;
    let song = if raw { Song::from_bytes_unrepaired(&bytes) } else { Song::from_bytes(&bytes) };
    Ok(Player::new(song))
}
