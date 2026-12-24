/// Refusals and failures the person can read. `Display` never contains a credential.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("On-device only is on. {0} would receive this request outside your computer. To allow it, {switch}.", switch = guard::policy::switch())]
    OnDeviceOnly(String),
    /// Stopped here, before anything was sent.
    #[error("{0}")]
    Refused(String),
    /// The request left, and what came back can't be used. It may have taken effect.
    #[error("{0}")]
    Unread(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0} is not reachable. Check the address and your connection, then retry.")]
    Unreachable(String),
    #[error("{0} took too long to answer.")]
    Timeout(String),
    #[error("{0} sent more than Mercury reads in one answer.")]
    TooLarge(String),
    #[error("{0} answered with a redirect. Mercury does not follow redirects.")]
    Redirected(String),
    /// Carries the `WWW-Authenticate` header for discovery.
    #[error("This address asks you to sign in.")]
    Unauthorized(String),
    #[error("{0} no longer accepts this sign-in. Connect it again.")]
    SignIn(String),
    #[error("{from} answered {code}: {message}")]
    Answer {
        from: String,
        code: i64,
        message: String,
    },
    #[error("This connection was not found.")]
    Missing,
    #[error("Mercury could not store this connection: {0}")]
    Storage(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn refuse<T>(message: impl Into<String>) -> Result<T> {
    Err(Error::Refused(message.into()))
}

pub(crate) fn invalid<T>(message: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(message.into()))
}
