//! Cuts a picture into lines of letter shapes.

use crate::{HEIGHT, WIDTH};
use std::collections::HashMap;

/// Shorter than this, it's a mark such as a full stop, not a letter.
pub const LETTER_HEIGHT: i32 = 7;
/// Larger than this, across or down, it's artwork.
const LARGEST: (i32, i32) = (70, 60);

/// A row of pixels that touch: its line, and where it starts and ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Run {
    y: i32,
    start: i32,
    end: i32,
}

/// The right and bottom are just past the last pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn join(&self, other: &Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn is_inside(&self, other: &Self) -> bool {
        self.left >= other.left && self.right <= other.right
    }
}

/// Pixels that hang together.
#[derive(Debug)]
struct Blob {
    area: Area,
    runs: Vec<Run>,
}

/// A letter's pixels, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<bool>,
}

impl Shape {
    pub fn ink(&self) -> usize {
        self.pixels.iter().filter(|&&pixel| pixel).count()
    }

    pub fn has(&self, x: i32, y: i32) -> bool {
        self.pixels[(y * self.width + x) as usize]
    }
}

/// Every shape in a song, by its key.
pub type Shapes = HashMap<u64, Shape>;

/// One shape in a line, usually a letter.
#[derive(Clone, Debug)]
pub struct Glyph {
    pub area: Area,
    pub key: u64,
}

#[derive(Clone, Debug)]
pub struct Line {
    /// From the top of the capitals to the bottom of letters without tails.
    pub top: i32,
    pub bottom: i32,
    pub glyphs: Vec<Glyph>,
}

impl Line {
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// Which colours to look at, as one bit for each.
type Colors = u32;

/// Finds lines in every colour, and in every two colours, as a line is in two while it's being sung.
/// Looking at one colour at a time keeps outlines and shadows from joining the letters together.
///
/// `picture` has a colour's number for each pixel, and 0 is the background. The same words can be
/// in several of the lines.
pub fn find_lines(picture: &[u8], shapes: &mut Shapes) -> Vec<Line> {
    let mut counts = [0; 32];
    for &color in picture {
        counts[usize::from(color)] += 1;
    }
    let used: Vec<Colors> = (1..32).filter(|&i| counts[i] >= 4).take(7).map(|i| 1 << i).collect();
    let mut choices = used.clone();
    for (i, first) in used.iter().enumerate() {
        choices.extend(used[i + 1..].iter().map(|second| first | second));
    }
    if used.len() > 2 {
        choices.push(used.iter().sum());
    }
    choices.into_iter().flat_map(|colors| lines_in(picture, colors, shapes)).collect()
}

fn lines_in(picture: &[u8], colors: Colors, shapes: &mut Shapes) -> Vec<Line> {
    let mut blobs = find_blobs(picture, colors);
    blobs.retain(|blob| blob.area.width() <= LARGEST.0 && blob.area.height() <= LARGEST.1);
    let bands = find_bands(&blobs);
    for pair in bands.windows(2) {
        cut_tails(&mut blobs, pair[0], pair[1]);
    }

    let mut held: Vec<Vec<Blob>> = bands.iter().map(|_| Vec::new()).collect();
    for blob in blobs {
        if blob.runs.iter().map(|run| run.end - run.start).sum::<i32>() < 2 {
            continue;
        }
        let distance = |band: &Band| (band.0 + band.1 - blob.area.top - blob.area.bottom).abs();
        if let Some(i) = (0..bands.len()).min_by_key(|&i| distance(&bands[i])) {
            if distance(&bands[i]) <= bands[i].1 - bands[i].0 + 10 {
                held[i].push(blob);
            }
        }
    }
    bands
        .into_iter()
        .zip(held)
        .map(|((top, bottom), blobs)| Line {
            top,
            bottom,
            glyphs: join_dots(blobs).iter().map(|blob| glyph(blob, top, bottom, shapes)).collect(),
        })
        .collect()
}

/// Pixels that touch, corners included.
fn find_blobs(picture: &[u8], colors: Colors) -> Vec<Blob> {
    let mut runs: Vec<Run> = Vec::new();
    // Each run points to another in the same blob, or to itself.
    let mut parents: Vec<usize> = Vec::new();
    let mut above = 0..0;
    for (y, row) in picture.chunks_exact(WIDTH).enumerate() {
        let first = runs.len();
        let mut x = 0;
        while x < WIDTH {
            let len = row[x..].iter().take_while(|&&color| colors >> color & 1 == 1).count();
            if len > 0 {
                let run = Run { y: y as i32, start: x as i32, end: (x + len) as i32 };
                let id = runs.len();
                parents.push(id);
                for other in above.clone() {
                    if runs[other].end >= run.start && runs[other].start <= run.end {
                        let (a, b) = (root(&mut parents, other), root(&mut parents, id));
                        parents[a.max(b)] = a.min(b);
                    }
                }
                runs.push(run);
            }
            x += len + 1;
        }
        above = first..runs.len();
    }

    // A blob's root is its first run, so it has a place before the others need it.
    let mut places = vec![0; runs.len()];
    let mut blobs: Vec<Blob> = Vec::new();
    for (i, &run) in runs.iter().enumerate() {
        let area = Area { left: run.start, top: run.y, right: run.end, bottom: run.y + 1 };
        let root = root(&mut parents, i);
        if root == i {
            places[i] = blobs.len();
            blobs.push(Blob { area, runs: vec![run] });
        } else {
            let blob = &mut blobs[places[root]];
            blob.area = blob.area.join(&area);
            blob.runs.push(run);
        }
    }
    blobs
}

fn root(parents: &mut [usize], mut i: usize) -> usize {
    while parents[i] != i {
        parents[i] = parents[parents[i]];
        i = parents[i];
    }
    i
}

/// The top and bottom of a line of words.
type Band = (i32, i32);

/// Works out where the lines are from whatever is tall enough to be a letter.
fn find_bands(blobs: &[Blob]) -> Vec<Band> {
    let mut tall: Vec<Band> = blobs
        .iter()
        .filter(|blob| blob.area.height() >= LETTER_HEIGHT)
        .map(|blob| (blob.area.top, blob.area.bottom))
        .collect();
    tall.sort_by_key(|(top, bottom)| top + bottom);
    let mut rows: Vec<Vec<Band>> = Vec::new();
    for (top, bottom) in tall {
        let fits = rows.last().is_some_and(|row| {
            let len = row.len() as i32;
            let row_top = row.iter().map(|band| band.0).sum::<i32>() / len;
            let row_bottom = row.iter().map(|band| band.1).sum::<i32>() / len;
            (top + bottom) / 2 < row_bottom - 1 && top < row_bottom && bottom > row_top
        });
        match rows.last_mut() {
            Some(row) if fits => row.push((top, bottom)),
            _ => rows.push(vec![(top, bottom)]),
        }
    }
    // Real lines don't overlap. When two do, the smaller is only a few tall apostrophes.
    let mut bands: Vec<(Band, usize)> = Vec::new();
    for row in &rows {
        let mut tops: Vec<i32> = row.iter().map(|band| band.0).collect();
        let mut bottoms: Vec<i32> = row.iter().map(|band| band.1).collect();
        tops.sort_unstable();
        bottoms.sort_unstable();
        let band = (tops[tops.len() / 4], bottoms[bottoms.len() / 2]);
        match bands.last_mut() {
            Some((last, len)) if band.0 < last.1 && last.0 < band.1 => {
                if row.len() > *len {
                    (*last, *len) = (band, row.len());
                }
            }
            _ => bands.push((band, row.len())),
        }
    }
    let mut bands: Vec<Band> = bands.into_iter().map(|(band, _)| band).collect();
    bands.sort_unstable();
    bands
}

/// The tail of a letter can touch a tall letter on the line below. This cuts them apart where the
/// lower line starts.
fn cut_tails(blobs: &mut Vec<Blob>, upper: Band, lower: Band) {
    if lower.0 < upper.1 {
        return;
    }
    let mut i = 0;
    while i < blobs.len() {
        let area = blobs[i].area;
        if area.top < upper.1 - 3 && area.bottom > lower.0 + 4 {
            let (above, below): (Vec<Run>, Vec<Run>) =
                blobs.swap_remove(i).runs.into_iter().partition(|run| run.y < lower.0);
            for runs in [above, below] {
                // A half may no longer hang together.
                let mut picture = vec![0; WIDTH * HEIGHT];
                for run in runs {
                    let row = run.y as usize * WIDTH;
                    picture[row + run.start as usize..row + run.end as usize].fill(1);
                }
                blobs.extend(find_blobs(&picture, 1 << 1));
            }
        } else {
            i += 1;
        }
    }
}

/// Sorts a line from left to right, and joins parts that sit one above the other, as in an i.
fn join_dots(mut blobs: Vec<Blob>) -> Vec<Blob> {
    blobs.sort_by_key(|blob| (blob.area.left, blob.area.top));
    let mut joined: Vec<Blob> = Vec::new();
    for blob in blobs {
        let a = blob.area;
        let partner = joined.iter_mut().rev().take(2).find(|other| {
            let b = other.area;
            let overlap = a.right.min(b.right) - a.left.max(b.left);
            let is_stacked =
                overlap * 2 >= a.width().min(b.width()) && (a.top >= b.bottom || b.top >= a.bottom);
            let is_mark = a.height() < LETTER_HEIGHT && a.is_inside(&b)
                || b.height() < LETTER_HEIGHT && b.is_inside(&a);
            overlap > 0 && (is_stacked || is_mark)
        });
        match partner {
            Some(other) => {
                other.area = other.area.join(&a);
                other.runs.extend(blob.runs);
            }
            None => joined.push(blob),
        }
    }
    joined
}

/// Gives a shape its key, which is the same wherever the letter is on the screen.
///
/// The table holds these keys, so any change here means learning the table again.
fn glyph(blob: &Blob, top: i32, bottom: i32, shapes: &mut Shapes) -> Glyph {
    let area = blob.area;
    let (width, height) = (area.width(), area.height());
    let mut runs = blob.runs.clone();
    runs.sort_unstable();
    let mut key = 0xCBF2_9CE4_8422_2325_u64;
    let mut add = |value: i32| {
        key = (key ^ value as u64).wrapping_mul(0x100_0000_01B3);
        key ^= key >> 29;
    };
    add(width);
    add(height);
    for run in &runs {
        add((run.y - area.top) << 16 | (run.start - area.left) << 8 | (run.end - area.left));
    }
    // A full stop and an apostrophe can have the same shape, so where they sit counts too.
    if height * 2 < bottom - top {
        add(if area.top + area.bottom < top + bottom { 1001 } else { 1002 });
    }
    let key = key & super::table::KEY_MASK;
    shapes.entry(key).or_insert_with(|| {
        let mut pixels = vec![false; (width * height) as usize];
        for run in &runs {
            let row = (run.y - area.top) * width - area.left;
            pixels[(row + run.start) as usize..(row + run.end) as usize].fill(true);
        }
        Shape { width, height, pixels }
    });
    Glyph { area, key }
}
