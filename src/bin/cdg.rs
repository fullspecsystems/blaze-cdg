//! A small tool for trying the library on real files. Run it with no arguments for help.

use blaze_cdg::{Alpha, Player, Song, HEIGHT, RGBA_LEN, WIDTH};
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;

const HELP: &str = "\
cdg info FILE...            Show each file's condition, tab-separated
cdg shot FILE [SECONDS]     Write the picture at one moment to stdout, as PPM. Without one, it
                            picks the title card
cdg frames FILE FPS         Write every frame to stdout, as raw RGBA (300x216)
cdg lyrics FILE             Read the words, as an .lrc file
cdg pages FILE NEW-FOLDER   Write each finished screen of words, as PPM, named by its time
cdg repair FILE NEW-FILE    Write a repaired .cdg, or turn an .mcg into one (never over an
                            existing file)

Options:
  --parity-only    Make only the repairs that the disc's parity proves
  --raw            Make no repairs";

fn main() -> Result<(), Box<dyn Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut read: fn(&[u8]) -> Song = restored;
    args.retain(|arg| {
        match arg.as_str() {
            "--parity-only" => read = Song::from_bytes,
            "--raw" => read = Song::from_bytes_unrepaired,
            _ => return true,
        }
        false
    });
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut out = BufWriter::new(io::stdout().lock());
    match args[..] {
        ["info", ref files @ ..] if !files.is_empty() => {
            writeln!(out, "parity\tgraphics\trepaired\trestored\tlost\tseconds\tfile")?;
            for file in files {
                let player = open(file, read)?;
                let r = player.song().report();
                let seconds = player.duration_seconds();
                writeln!(
                    out,
                    "{:?}\t{}\t{}\t{}\t{}\t{seconds:.1}\t{file}",
                    r.parity, r.graphics, r.repaired, r.restored, r.lost
                )?;
            }
        }
        ["shot", file, ref seconds @ ..] if seconds.len() < 2 => {
            let mut player = open(file, read)?;
            let seconds = match seconds.first() {
                Some(seconds) => seconds.parse()?,
                None => player.song().title_seconds(),
            };
            player.seek_seconds(seconds);
            let mut rgba = vec![0; RGBA_LEN];
            player.screen().render(&mut rgba, Alpha::Opaque);
            write_ppm(&mut out, &rgba)?;
        }
        ["lyrics", file] => {
            let lyrics = read(&fs::read(file)?).lyrics();
            for line in &lyrics.lines {
                let (minutes, seconds) = ((line.start() / 60.0) as u32, line.start() % 60.0);
                writeln!(out, "[{minutes:02}:{seconds:05.2}]{}", line.text())?;
            }
            eprintln!("read {:.0}% of the lyrics", lyrics.share_read * 100.0);
        }
        ["pages", file, folder] => {
            let song = read(&fs::read(file)?);
            fs::create_dir(folder)?;
            let mut rgba = vec![0; RGBA_LEN];
            for page in song.pages() {
                page.screen().render(&mut rgba, Alpha::Opaque);
                let name = format!("{:07.2}.ppm", page.seconds());
                write_ppm(&mut BufWriter::new(File::create_new(Path::new(folder).join(name))?), &rgba)?;
            }
        }
        ["frames", file, fps] => {
            let fps: u32 = fps.parse()?;
            if fps == 0 {
                return Err("FPS must be at least 1".into());
            }
            let mut player = open(file, read)?;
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
            let song = read(&fs::read(file)?);
            File::create_new(new_file)?.write_all(&song.to_bytes())?;
            writeln!(out, "{:?}", song.report())?;
        }
        _ => return Err(HELP.into()),
    }
    out.flush()?;
    Ok(())
}

fn write_ppm(out: &mut impl Write, rgba: &[u8]) -> io::Result<()> {
    writeln!(out, "P6 {WIDTH} {HEIGHT} 255")?;
    for pixel in rgba.chunks_exact(4) {
        out.write_all(&pixel[..3])?;
    }
    out.flush()
}

fn restored(bytes: &[u8]) -> Song {
    let song = Song::from_bytes(bytes);
    song.restored(|| false).unwrap_or(song)
}

fn open(file: &str, read: fn(&[u8]) -> Song) -> Result<Player, Box<dyn Error>> {
    let bytes = fs::read(file).map_err(|error| format!("{file}: {error}"))?;
    Ok(Player::new(read(&bytes)))
}
