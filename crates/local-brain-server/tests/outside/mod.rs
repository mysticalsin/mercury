//! Files as somebody who means harm would send them, built here byte by byte.
#![allow(dead_code)]

/// A PDF of these objects, the first one being the catalog.
pub fn pdf(objects: &[Vec<u8>], trailer: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.5\n".to_vec();
    let mut places = vec![];
    for (number, object) in objects.iter().enumerate() {
        places.push(out.len());
        out.extend(format!("{} 0 obj\n", number + 1).bytes());
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    let start = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for place in places {
        out.extend(format!("{place:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R {trailer}>>\nstartxref\n{start}\n%%EOF\n", objects.len() + 1).bytes());
    out
}

fn stream(about: &str, content: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {about} /Length {} >>\nstream\n", content.len()).into_bytes();
    out.extend(content);
    out.extend(b"\nendstream");
    out
}

/// One page with this content stream. The page and the forms from object 5 on share the names.
fn page(about: &str, content: &[u8], names: &str, more: Vec<Vec<u8>>) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 300 300] >>".to_vec(),
        format!("<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << {names} >> >>").into_bytes(),
        stream(about, content),
    ];
    objects.extend(more);
    pdf(&objects, "")
}

fn form(names: &str, content: &str) -> Vec<u8> {
    stream(&format!("/Type /XObject /Subtype /Form /BBox [0 0 1 1] /Resources << {names} >>"), content.as_bytes())
}

/// A page that says these words.
pub fn says(words: &str) -> Vec<u8> {
    let font = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec();
    let content = format!("BT /F1 12 Tf 10 100 Td ({words}) Tj ET");
    page("", content.as_bytes(), "/Font << /F1 5 0 R >>", vec![font])
}

/// A form that draws itself.
pub fn draws_itself() -> Vec<u8> {
    let names = "/XObject << /Fm1 5 0 R >>";
    page("", b"/Fm1 Do", names, vec![form(names, "/Fm1 Do")])
}

/// Forty forms, each of which draws the next one twice: a million million drawings.
pub fn takes_forever() -> Vec<u8> {
    let next = |number: usize| format!("/XObject << /A {number} 0 R >>");
    let mut forms: Vec<Vec<u8>> = (5..45).map(|number| form(&next(number + 1), "/A Do /A Do")).collect();
    forms.push(form("", ""));
    page("", b"/A Do", &next(5), forms)
}

/// Bits from the lowest one up, as deflate writes them.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    used: u32,
}

impl Bits {
    fn put(&mut self, bit: u32) {
        if self.used.is_multiple_of(8) {
            self.out.push(0);
        }
        *self.out.last_mut().unwrap() |= (bit as u8) << (self.used % 8);
        self.used += 1;
    }

    /// A Huffman code, whose first bit is its highest.
    fn code(&mut self, code: u32, length: u32) {
        (0..length).rev().for_each(|at| self.put((code >> at) & 1));
    }
}

/// A zlib stream of about `megabytes` of nothing, in a two-hundredth of that.
fn nothing(megabytes: u64) -> Vec<u8> {
    let repeats = megabytes * 1024 * 1024 / 258;
    let mut bits = Bits { out: vec![0x78, 0x01], used: 16 };
    // The last block, with the fixed codes.
    [1, 1, 0].into_iter().for_each(|bit| bits.put(bit));
    bits.code(0x30, 8);
    for _ in 0..repeats {
        // 258 more of the byte before.
        bits.code(0xC5, 8);
        bits.code(0, 5);
    }
    bits.code(0, 7);
    let mut out = bits.out;
    let length = 1 + repeats * 258;
    out.extend((((length % 65_521) as u32) << 16 | 1).to_be_bytes());
    out
}

/// A small PDF whose one page unpacks to `megabytes`.
pub fn unpacks_to(megabytes: u64) -> Vec<u8> {
    page("/Filter /FlateDecode", &nothing(megabytes), "", vec![])
}

/// A PDF that asks for a password Mercury does not have.
pub fn locked_pdf() -> Vec<u8> {
    let key = "0".repeat(64);
    let lock = format!("<< /Filter /Standard /V 1 /R 2 /O <{key}> /U <{key}> /P -4 >>").into_bytes();
    let objects = [b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(), b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec(), lock];
    pdf(&objects, "/ID [<00> <00>] /Encrypt 3 0 R ")
}

/// What Word writes for a document with a password: not a ZIP, but an older kind of container.
pub fn locked_word() -> Vec<u8> {
    let mut out = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    out.resize(512, 0);
    out.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
    out
}
