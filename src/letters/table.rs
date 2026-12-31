//! Letters by their shapes.

/// Learned from the lettering of about 1,600 songs. It has no pictures or words: only a key for
/// each shape, and the letter it stands for.
///
/// It starts with `CDGL`. Next comes the number of labels, and each label with its length in
/// front. The rest is shapes, in order of their keys: 5 bytes of key, and 2 for the label's number.
/// Numbers are little-endian.
const TABLE: &[u8] = include_bytes!("table.bin");
const KEY_LEN: usize = 5;
const ENTRY_LEN: usize = KEY_LEN + 2;

/// The part of a key that the table keeps.
pub const KEY_MASK: u64 = (1 << (8 * KEY_LEN)) - 1;

/// Stands for a shape that is both I and l in its font. The letters around it decide.
pub const I_OR_L: &str = "\u{1}";

pub struct Table {
    labels: Vec<&'static str>,
    entries: &'static [u8],
}

impl Table {
    pub fn new() -> Self {
        let read = |at: usize| usize::from(TABLE[at]) | usize::from(TABLE[at + 1]) << 8;
        let mut at = 6;
        let labels = (0..read(4))
            .map(|_| {
                let start = at + 1;
                at = start + usize::from(TABLE[at]);
                std::str::from_utf8(&TABLE[start..at]).expect("the labels are text")
            })
            .collect();
        Self { labels, entries: &TABLE[at..] }
    }

    /// The letter with this shape, or several if they touch.
    pub fn get(&self, key: u64) -> Option<&'static str> {
        let entry = |i: usize| &self.entries[i * ENTRY_LEN..][..ENTRY_LEN];
        let key_of =
            |i: usize| entry(i)[..KEY_LEN].iter().rev().fold(0, |key, &byte| key << 8 | u64::from(byte));
        let (mut low, mut high) = (0, self.entries.len() / ENTRY_LEN);
        while low < high {
            let middle = (low + high) / 2;
            if key_of(middle) < key {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        if low * ENTRY_LEN == self.entries.len() || key_of(low) != key {
            return None;
        }
        let label = &entry(low)[KEY_LEN..];
        Some(self.labels[usize::from(label[0]) | usize::from(label[1]) << 8])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_can_be_found() {
        let table = Table::new();
        assert_eq!(table.entries.len() % ENTRY_LEN, 0);
        let mut last = None;
        for entry in table.entries.chunks_exact(ENTRY_LEN) {
            let mut key = [0; 8];
            key[..KEY_LEN].copy_from_slice(&entry[..KEY_LEN]);
            let key = u64::from_le_bytes(key);
            assert!(last < Some(key), "the keys are in order");
            assert!(!table.get(key).unwrap().is_empty());
            last = Some(key);
        }
        assert_eq!(table.get(KEY_MASK), None);
    }
}
