//! Just enough of Apple's binary property lists to read Safari's bookmarks: texts, lists and
//! dictionaries. Everything else is passed over.

use std::collections::BTreeMap;

const DEPTH: usize = 32;
/// The most values read, so that a file that points at itself over and over ends.
const MOST: usize = 500_000;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    Text(String),
    List(Vec<Value>),
    Map(BTreeMap<String, Value>),
    Other,
}

impl Value {
    pub(super) fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(map) => map.get(key),
            _ => None,
        }
    }

    pub(super) fn text(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Value::Text(text)) => Some(text),
            _ => None,
        }
    }

    pub(super) fn list(&self, key: &str) -> &[Value] {
        match self.get(key) {
            Some(Value::List(list)) => list,
            _ => &[],
        }
    }
}

struct File<'a> {
    data: &'a [u8],
    offsets: Vec<usize>,
    reference: usize,
    read: usize,
}

fn number(bytes: &[u8]) -> Option<usize> {
    (bytes.len() <= 8).then(|| bytes.iter().fold(0u64, |n, b| n << 8 | u64::from(*b))).and_then(|n| usize::try_from(n).ok())
}

impl File<'_> {
    fn slice(&self, at: usize, length: usize) -> Option<&[u8]> {
        self.data.get(at..at.checked_add(length)?)
    }

    /// The count of an object and where its content starts.
    fn count(&self, at: usize) -> Option<(usize, usize)> {
        let short = usize::from(self.data.get(at)? & 0x0f);
        if short != 0x0f {
            return Some((short, at + 1));
        }
        // A longer count is a number of its own behind the marker.
        let size = 1usize << (self.data.get(at + 1)? & 0x0f).min(4);
        Some((number(self.slice(at + 2, size)?)?, at + 2 + size))
    }

    fn value(&mut self, index: usize, depth: usize) -> Option<Value> {
        self.read += 1;
        if depth > DEPTH || self.read > MOST {
            return None;
        }
        let at = *self.offsets.get(index)?;
        let marker = *self.data.get(at)?;
        Some(match marker >> 4 {
            0x5 => {
                let (length, start) = self.count(at)?;
                Value::Text(String::from_utf8_lossy(self.slice(start, length)?).into_owned())
            }
            0x6 => {
                let (length, start) = self.count(at)?;
                let units: Vec<u16> = self.slice(start, length.checked_mul(2)?)?.as_chunks::<2>().0.iter().copied().map(u16::from_be_bytes).collect();
                Value::Text(String::from_utf16_lossy(&units))
            }
            0xA => {
                let (length, start) = self.count(at)?;
                let mut list = Vec::new();
                for n in 0..length {
                    let child = number(self.slice(start + n * self.reference, self.reference)?)?;
                    list.push(self.value(child, depth + 1)?);
                }
                Value::List(list)
            }
            0xD => {
                let (length, start) = self.count(at)?;
                let mut map = BTreeMap::new();
                for n in 0..length {
                    let key = number(self.slice(start + n * self.reference, self.reference)?)?;
                    let value = number(self.slice(start + (length + n) * self.reference, self.reference)?)?;
                    if let Value::Text(key) = self.value(key, depth + 1)? {
                        let value = self.value(value, depth + 1)?;
                        map.insert(key, value);
                    }
                }
                Value::Map(map)
            }
            _ => Value::Other,
        })
    }
}

/// `None` when this is not a binary property list, or a damaged one.
pub(super) fn read(data: &[u8]) -> Option<Value> {
    if !data.starts_with(b"bplist00") || data.len() < 40 {
        return None;
    }
    let tail = &data[data.len() - 32..];
    let (width, reference) = (usize::from(tail[6]), usize::from(tail[7]));
    let (objects, top, table) = (number(&tail[8..16])?, number(&tail[16..24])?, number(&tail[24..32])?);
    if !(1..=8).contains(&width) || !(1..=8).contains(&reference) || objects > MOST {
        return None;
    }
    let offsets = data.get(table..table.checked_add(objects.checked_mul(width)?)?)?.chunks_exact(width).map(number).collect::<Option<Vec<_>>>()?;
    File { data, offsets, reference, read: 0 }.value(top, 0)
}
