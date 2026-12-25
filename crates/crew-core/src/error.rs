use std::fmt;

/// A refusal the person can read. `status` is the HTTP status the API answers with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub status: u16,
    pub message: String,
    /// Set when the session itself is over, for the `X-Session-Ended` header.
    pub ended: Option<&'static str>,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self { status, message: message.into(), ended: None }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        tracing::error!("database: {error}");
        if error.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull) {
            return Self::new(507, crate::headroom::FULL);
        }
        Self::new(500, "The local database could not complete this request.")
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        tracing::error!("stored record: {error}");
        Self::new(500, "A stored record could not be read.")
    }
}

pub fn require(condition: bool, status: u16, message: &str) -> Result<()> {
    if condition { Ok(()) } else { Err(Error::new(status, message)) }
}

/// 403 with the standard wording.
pub fn allow(condition: bool) -> Result<()> {
    require(condition, 403, "You don’t have access to this item.")
}

/// 422. The request was understood but cannot be done as written.
pub fn valid(condition: bool, message: &str) -> Result<()> {
    require(condition, 422, message)
}

pub fn stale<T>() -> Result<T> {
    Err(Error::new(409, "This changed in another window. Reopen it before saving."))
}
