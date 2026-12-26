//! Outbound network guard and secret storage shared by every crate that leaves the process.
#![forbid(unsafe_code)]

pub mod approved;
pub mod net;
pub mod policy;
pub mod secrets;

/// Constant-time equality comparison for secrets, bearer tokens, and digest hex strings.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}
