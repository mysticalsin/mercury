//! Outbound network guard and secret storage shared by every crate that leaves the process.
#![forbid(unsafe_code)]

pub mod approved;
pub mod net;
pub mod policy;
pub mod secrets;
