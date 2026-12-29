//! Turns raw network bytes into complete event payloads. Bytes are decoded only once a whole line
//! has arrived, so a character or an event cut between two packets is never damaged.

const MAX_LINE: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    /// Server-sent events. The payload is the joined `data` lines.
    Events,
    /// One JSON document per line.
    Lines,
}

pub(crate) struct Decoder {
    format: Format,
    buffer: Vec<u8>,
    scanned: usize,
    data: String,
}

impl Decoder {
    pub fn new(format: Format) -> Self {
        Self { format, buffer: Vec::new(), scanned: 0, data: String::new() }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    pub fn overflowed(&self) -> bool {
        self.buffer.len() + self.data.len() > MAX_LINE
    }

    /// The next complete payload, if one has fully arrived.
    pub fn next(&mut self) -> Option<String> {
        while let Some(at) = self.buffer[self.scanned..].iter().position(|byte| *byte == b'\n') {
            let rest = self.buffer.split_off(self.scanned + at + 1);
            let line = std::mem::replace(&mut self.buffer, rest);
            self.scanned = 0;
            if let Some(payload) = self.line(&line) {
                return Some(payload);
            }
        }
        self.scanned = self.buffer.len();
        None
    }

    /// The last payload of a stream that closed without a final line break.
    pub fn finish(&mut self) -> Option<String> {
        let line = std::mem::take(&mut self.buffer);
        self.scanned = 0;
        self.line(&line).or_else(|| Some(std::mem::take(&mut self.data)).filter(|data| !data.is_empty()))
    }

    fn line(&mut self, line: &[u8]) -> Option<String> {
        let line = String::from_utf8_lossy(line);
        let line = line.trim_end_matches(['\n', '\r']);
        if self.format == Format::Lines {
            return Some(line.trim().to_owned()).filter(|line| !line.is_empty());
        }
        if line.is_empty() {
            return Some(std::mem::take(&mut self.data)).filter(|data| !data.is_empty());
        }
        if let Some(data) = line.strip_prefix("data:") {
            if !self.data.is_empty() {
                self.data.push('\n');
            }
            self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(format: Format, input: &[u8], size: usize) -> Vec<String> {
        let mut decoder = Decoder::new(format);
        let mut out = Vec::new();
        for chunk in input.chunks(size) {
            decoder.push(chunk);
            while let Some(payload) = decoder.next() {
                out.push(payload);
            }
        }
        out.extend(decoder.finish());
        out
    }

    #[test]
    fn every_split_gives_the_same_events() {
        let input = ": keep-alive\r\n\r\nevent: a\ndata: {\"t\":\"héllo 🌍\"}\n\ndata: one\ndata: two\n\ndata: [DONE]\n\n";
        for size in 1..input.len() {
            assert_eq!(all(Format::Events, input.as_bytes(), size), ["{\"t\":\"héllo 🌍\"}", "one\ntwo", "[DONE]"]);
        }
    }

    #[test]
    fn lines_survive_splits_and_a_missing_final_break() {
        let input = "{\"a\":\"日本\"}\n\n{\"b\":2}";
        for size in 1..input.len() {
            assert_eq!(all(Format::Lines, input.as_bytes(), size), ["{\"a\":\"日本\"}", "{\"b\":2}"]);
        }
    }

    #[test]
    fn an_endless_line_is_reported() {
        let mut decoder = Decoder::new(Format::Lines);
        decoder.push(&vec![b'x'; MAX_LINE + 1]);
        assert!(decoder.next().is_none() && decoder.overflowed());
    }
}
