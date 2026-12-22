/// A refusal or failure the person can read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The request cannot be carried out as written.
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Missing(String),
    /// Something else has to happen first.
    #[error("{0}")]
    Conflict(String),
    #[error("Cancelled.")]
    Cancelled,
    /// The other side of a download misbehaved.
    #[error("{0}")]
    Remote(String),
    #[error("{0}")]
    Failed(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn status(&self) -> u16 {
        match self {
            Self::Invalid(_) => 422,
            Self::Missing(_) => 404,
            Self::Conflict(_) | Self::Cancelled => 409,
            Self::Remote(_) => 502,
            Self::Failed(_) => 500,
        }
    }

    pub(crate) fn io(what: &str, error: impl std::fmt::Display) -> Self {
        Self::Failed(format!("{what}: {error}"))
    }
}
