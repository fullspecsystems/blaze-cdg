//! Reads the words on the screen, by looking up the shape of each letter.
//!
//! Karaoke companies used a few fonts, and a letter is the same pixels each time, so there's no need
//! to recognise anything: a letter is either in the table or it isn't.

mod shapes;
mod table;

use shapes::{find_lines, Area, Glyph, Line, Shape, Shapes, LETTER_HEIGHT};
use std::collections::{BTreeMap, HashMap};
use table::{Table, I_OR_L};

/// Stands for a letter that couldn't be read.
pub const UNREAD: char = '□';

/// A line of words found on one screen.
pub struct Found {
    pub words: Vec<(String, Area)>,
    /// The share of its letters that could be read.
    pub share_read: f64,
}

/// Reads all of a song's screens together. A song uses few fonts, so its spacing, and how to take
/// touching letters apart, are worked out from all of it.
///
/// Each picture has a colour's number for each pixel, and 0 is the background.
pub fn read(pictures: impl Iterator<Item = Vec<u8>>) -> Vec<Vec<Found>> {
    let table = Table::new();
    let mut shapes = Shapes::new();
    let pages: Vec<Vec<Line>> = pictures
        .map(|picture| {
            let lines = find_lines(&picture, &mut shapes);
            choose(lines, &table, &shapes)
        })
        .collect();
    let mut reader = Reader::new(&table, &shapes, pages.iter().flatten());
    pages.iter().map(|lines| lines.iter().filter_map(|line| reader.read(line)).collect()).collect()
}

fn count_known(line: &Line, table: &Table) -> usize {
    line.glyphs.iter().filter(|glyph| table.get(glyph.key).is_some()).count()
}

/// Of the lines in the same place, keeps the one with the most pixels in letters that can be read,
/// less those in ones that can't. Counting letters instead would favour broken ones: in some fonts,
/// an h without its thin parts looks like an h and an n.
fn choose(lines: Vec<Line>, table: &Table, shapes: &Shapes) -> Vec<Line> {
    let ink = |glyph: &Glyph| {
        let ink = shapes[&glyph.key].ink() as i64;
        if table.get(glyph.key).is_some() {
            ink
        } else {
            -ink
        }
    };
    let mut scored: Vec<(i64, Line)> =
        lines.into_iter().map(|line| (-line.glyphs.iter().map(ink).sum::<i64>(), line)).collect();
    scored.sort_by_key(|(score, _)| *score);
    let mut chosen: Vec<Line> = Vec::new();
    for (_, line) in scored {
        let is_taken = chosen.iter().any(|other| {
            let overlap = line.bottom.min(other.bottom) - line.top.max(other.top);
            overlap * 3 > line.height().min(other.height())
        });
        if !is_taken {
            chosen.push(line);
        }
    }
    chosen.sort_by_key(|line| line.top);
    chosen
}

struct Reader<'a> {
    table: &'a Table,
    shapes: &'a Shapes,
    /// The song's own letters, for taking touching ones apart.
    letters: Vec<(&'a Shape, &'static str)>,
    /// For each height of line, the gap from which two letters are in different words.
    spaces: BTreeMap<i32, i32>,
    /// What came of taking each unknown shape apart.
    tried: HashMap<u64, Option<String>>,
}

impl<'a> Reader<'a> {
    fn new(table: &'a Table, shapes: &'a Shapes, lines: impl Iterator<Item = &'a Line>) -> Self {
        let mut letters = BTreeMap::new();
        let mut gaps: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
        for line in lines {
            if line.glyphs.len() < 3 || count_known(line, table) * 10 < line.glyphs.len() * 6 {
                continue;
            }
            for glyph in &line.glyphs {
                if let Some(text) = table.get(glyph.key) {
                    letters.insert(glyph.key, (&shapes[&glyph.key], text));
                }
            }
            let between = line.glyphs.windows(2).map(|pair| gap(&pair[0], &pair[1]).clamp(0, 16));
            gaps.entry(line.height()).or_default().extend(between);
        }
        let spaces = gaps
            .keys()
            .map(|&height| {
                // Lines a pixel taller or shorter are in the same font.
                let similar: Vec<i32> =
                    gaps.range(height - 1..=height + 1).flat_map(|(_, gaps)| gaps).copied().collect();
                (height, space(&similar, height))
            })
            .collect();
        let letters = letters
            .into_values()
            .filter(|(shape, _)| shape.height >= LETTER_HEIGHT && shape.width >= 2)
            .collect();
        Self { table, shapes, letters, spaces, tried: HashMap::new() }
    }

    /// Reads a line. Gives nothing if too little of it looks like words.
    fn read(&mut self, line: &Line) -> Option<Found> {
        let total = line.glyphs.len();
        let known = count_known(line, self.table);
        let letters: Vec<Option<String>> = line.glyphs.iter().map(|glyph| self.letter(line, glyph)).collect();
        let read = letters.iter().flatten().count();
        let has_words =
            letters.iter().flatten().any(|text| text == I_OR_L || text.chars().any(char::is_alphanumeric));
        if !has_words || read * 10 < total * 6 || (total < 3 && known < total) {
            return None;
        }

        let space = self.spaces.get(&line.height()).copied().unwrap_or(usual_space(line.height()));
        let mut words: Vec<(String, Area)> = Vec::new();
        let mut last: Option<(&Glyph, bool)> = None;
        for (glyph, letter) in line.glyphs.iter().zip(&letters) {
            let is_apostrophe = letter.as_deref() == Some("'");
            let starts_word = last.map_or(true, |(last, was_apostrophe)| {
                // Apostrophes stand further off.
                let space = if is_apostrophe || was_apostrophe { space * 3 / 2 } else { space };
                gap(last, glyph) >= space
            });
            if starts_word {
                words.push((String::new(), glyph.area));
            }
            if let Some((word, area)) = words.last_mut() {
                match letter {
                    Some(letter) => word.push_str(letter),
                    None => word.push(UNREAD),
                }
                *area = area.join(&glyph.area);
            }
            last = Some((glyph, is_apostrophe));
        }
        join_endings(&mut words);
        for (word, area) in &mut words {
            *word = tell_i_from_l(&word.replace("''", "\""));
            (area.top, area.bottom) = (line.top, line.bottom);
        }
        Some(Found { words, share_read: read as f64 / total as f64 })
    }

    fn letter(&mut self, line: &Line, glyph: &Glyph) -> Option<String> {
        if let Some(text) = self.table.get(glyph.key) {
            return Some(text.to_owned());
        }
        let (width, height) = (glyph.area.width(), glyph.area.height());
        // Only an apostrophe starts near the top of the line and stops well above the bottom.
        let is_high = glyph.area.top < line.top + line.height() / 4
            && glyph.area.bottom <= line.top + line.height() * 2 / 3;
        if is_high && height >= 3 && width * 2 < line.height() {
            return Some("'".to_owned());
        }
        if height < LETTER_HEIGHT || width < 8 {
            return None;
        }
        let (shapes, letters) = (self.shapes, &self.letters);
        self.tried.entry(glyph.key).or_insert_with(|| take_apart(&shapes[&glyph.key], letters, 4)).clone()
    }
}

fn gap(left: &Glyph, right: &Glyph) -> i32 {
    right.area.left - left.area.right
}

/// The space between words in most fonts, as a gap in pixels.
fn usual_space(height: i32) -> i32 {
    (13 * height.max(7) + 39) / 40
}

/// Finds the gap that best divides all the gaps into two groups: those inside words, and those
/// between them.
fn space(gaps: &[i32], height: i32) -> i32 {
    let mut best = (0.0, usual_space(height));
    if gaps.len() < 40 {
        return best.1;
    }
    let count = gaps.len() as f64;
    let mean = |gaps: &mut dyn Iterator<Item = i32>, count: f64| f64::from(gaps.sum::<i32>()) / count;
    for limit in 2..=12 {
        let inside = gaps.iter().filter(|&&gap| gap < limit).count() as f64;
        let between = count - inside;
        if inside < count * 0.3 || between < count * 0.05 {
            continue;
        }
        let difference = mean(&mut gaps.iter().copied().filter(|&gap| gap >= limit), between)
            - mean(&mut gaps.iter().copied().filter(|&gap| gap < limit), inside);
        let score = inside * between * difference * difference;
        if score > best.0 * 1.0001 {
            best = (score, limit);
        }
    }
    best.1
}

/// Takes touching letters apart, if the song's own letters explain every pixel. It works from the
/// left, and `most` is how many letters to try.
fn take_apart(shape: &Shape, letters: &[(&Shape, &str)], most: u32) -> Option<String> {
    let has_ink = |&x: &i32| (0..shape.height).any(|y| shape.has(x, y));
    let Some(left) = (0..shape.width).find(has_ink) else {
        return Some(String::new());
    };
    if most == 0 {
        return None;
    }
    let mut fits: Vec<(i32, i32, i32, usize)> = Vec::new();
    for (i, (letter, _)) in letters.iter().enumerate() {
        if left + letter.width > shape.width {
            continue;
        }
        for top in 0..=shape.height - letter.height {
            if let Some(extra) = fit(shape, letter, left, top) {
                fits.push((extra - letter.width, extra, top, i));
            }
        }
    }
    fits.sort_unstable();
    fits.into_iter().take(4).find_map(|(_, _, top, i)| {
        let (letter, text) = letters[i];
        let mut rest = shape.clone();
        for y in 0..letter.height {
            for x in 0..letter.width {
                if letter.has(x, y) {
                    rest.pixels[((top + y) * shape.width + left + x) as usize] = false;
                }
            }
        }
        take_apart(&rest, letters, most - 1).map(|more| format!("{text}{more}"))
    })
}

/// Checks a letter against part of a shape. Gives the number of pixels it doesn't explain. Those
/// can only be at its right edge, where the next letter begins.
fn fit(shape: &Shape, letter: &Shape, left: i32, top: i32) -> Option<i32> {
    let mut extra = 0;
    for x in 0..letter.width {
        for y in 0..shape.height {
            let expected = (top..top + letter.height).contains(&y) && letter.has(x, y - top);
            match (shape.has(left + x, y), expected) {
                (false, true) => return None,
                (true, false) if x < letter.width - 2 => return None,
                (true, false) => extra += 1,
                _ => {}
            }
        }
    }
    (extra <= 6).then_some(extra)
}

/// Some fonts leave so much room around an apostrophe that "don't" looks like two words.
fn join_endings(words: &mut Vec<(String, Area)>) {
    const ENDINGS: [&str; 8] = ["t", "s", "m", "d", "ll", "\u{1}\u{1}", "re", "ve"];
    let mut i = 1;
    while i < words.len() {
        let is_split = match words[i].0.strip_prefix('\'') {
            Some(ending) => ENDINGS.contains(&ending.to_lowercase().as_str()),
            None => words[i - 1].0.ends_with('\'') && ENDINGS.contains(&words[i].0.to_lowercase().as_str()),
        };
        if is_split {
            let (ending, area) = words.remove(i);
            let word = &mut words[i - 1];
            word.0.push_str(&ending);
            word.1 = word.1.join(&area);
        } else {
            i += 1;
        }
    }
}

/// In many fonts a capital I and a small l are the same shape. This goes by the letters beside them.
fn tell_i_from_l(word: &str) -> String {
    const EITHER: char = '\u{1}';
    let letters: Vec<char> = word.chars().collect();
    let at = |i: Option<usize>| i.and_then(|i| letters.get(i)).copied();
    let is_letter = |c: &char| c.is_alphabetic() || matches!(*c, '\'' | EITHER);
    let decide = |i: usize| {
        let (before, after) = (at(i.checked_sub(1)), at(Some(i + 1)));
        if before.into_iter().chain(after).any(|c| c.is_ascii_digit()) {
            return '1';
        }
        let is_capital = match (before.filter(is_letter), after.filter(is_letter)) {
            (None, None) => true,
            // As in "Ill" and "lls".
            (None, Some(EITHER)) => !at(Some(i + 2)).is_some_and(char::is_lowercase),
            // I'm, In, If, It, Is, Im, Ir, Ic, Ig, Id, Iv: no word starts with l and one of these.
            (None, Some(after)) => after.is_uppercase() || "'nftsmrcgdv".contains(after),
            (Some(before), after) => {
                before.is_uppercase() && after.map_or(true, |after| after.is_uppercase() || after == '\'')
            }
        };
        if is_capital {
            'I'
        } else {
            'l'
        }
    };
    letters.iter().enumerate().map(|(i, &c)| if c == EITHER { decide(i) } else { c }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i_and_l_go_by_their_neighbours() {
        let read = |word: &str| tell_i_from_l(&word.replace('|', "\u{1}"));
        for word in ["I", "I'm", "In", "It", "I'll", "love", "always", "WILD", "girl", "will", "WISH"] {
            let ambiguous: String = word.replace(['I', 'l'], "|");
            assert_eq!(read(&ambiguous), word);
        }
        assert_eq!(read("|0"), "10");
    }

    #[test]
    fn endings_are_joined() {
        let area = |left| Area { left, top: 0, right: left + 10, bottom: 14 };
        let read = |line: &str| {
            let mut words = line.split(' ').zip(0..).map(|(word, i)| (word.into(), area(i * 15))).collect();
            join_endings(&mut words);
            let joined: Vec<&str> = words.iter().map(|(word, _)| word.as_str()).collect();
            joined.join(" ")
        };
        assert_eq!(read("I don' t know"), "I don't know");
        assert_eq!(read("we 'll see"), "we'll see");
        assert_eq!(read("rockin' this 'til I drop"), "rockin' this 'til I drop");
    }

    fn shape(rows: &[&str]) -> Shape {
        let pixels = rows.iter().flat_map(|row| row.chars().map(|c| c == '#')).collect();
        Shape { width: rows[0].len() as i32, height: rows.len() as i32, pixels }
    }

    #[test]
    fn touching_letters_come_apart() {
        let l = shape(&["#  ", "#  ", "###"]);
        let o = shape(&["###", "# #", "###"]);
        let letters = [(&l, "L"), (&o, "O")];
        let both = shape(&["#  ###", "#  # #", "######"]);
        assert_eq!(take_apart(&both, &letters, 4).as_deref(), Some("LO"));
        let strange = shape(&["#  ###", "#  ###", "######"]);
        assert_eq!(take_apart(&strange, &letters, 4), None, "one pixel isn't explained");
    }

    #[test]
    fn spaces_are_the_wider_group_of_gaps() {
        let mut gaps = vec![1; 60];
        gaps.extend([2; 30]);
        gaps.extend([8; 20]);
        assert_eq!(space(&gaps, 14), 3);
        assert_eq!(space(&[1, 9], 14), usual_space(14), "too few to go by");
    }
}
