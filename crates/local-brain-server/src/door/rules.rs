//! One line per path that exists on a server. What is not here answers 404.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Anyone,
    /// Everybody who is signed in. The inner app checks what they may see and change, as on a Mac.
    Member,
    /// The owner of the server.
    Owner,
    /// It needs the person's own computer, or it has no place on a server.
    Never,
}

#[derive(Debug)]
pub struct Rule {
    /// Exactly as a router writes it.
    pub path: &'static str,
    /// GET and HEAD.
    pub read: Who,
    /// Everything else.
    pub write: Who,
    /// A write needs a sign-in that is less than ten minutes old.
    pub fresh: bool,
}

pub const RULES: &[Rule] = &[];

/// Operations under `/api/w/{wid}/action/{op}` that need a fresh sign-in.
pub const FRESH_ACTIONS: &[&str] = &[];

pub fn find(path: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| rule.path == path)
}
