//! Addresses of public websites a person or operator names.

use url::Url;

use crate::error::{Error, Result, require, valid};
use crate::store::Config;

/// The lowercase origin of a public page address without credentials or parameters.
pub fn validate_address(address: &str) -> Result<String> {
    let usage = "Use a public webpage URL without credentials or parameters.";
    let plain = !address.chars().any(|c| c.is_whitespace() || c.is_control() || c == '\\');
    valid(plain && !address.contains(['?', '#']), usage)?;
    let (scheme, rest) = address.split_once("://").ok_or_else(|| Error::new(422, usage))?;
    let scheme = scheme.to_ascii_lowercase();
    let host = rest.split('/').next().unwrap_or("");
    valid(matches!(&*scheme, "http" | "https") && !host.is_empty() && !host.contains('@'), usage)?;
    let url = Url::parse(address).map_err(|_| Error::new(422, "Check the URL."))?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1"));
    valid(url.port() != Some(0), usage)?;
    valid(scheme == "https" || local, "Use HTTPS for public websites.")?;
    Ok(format!("{scheme}://{}", host.to_lowercase()))
}

/// Refuses an address whose written origin differs from the one a request would use.
pub fn canonical(address: &str, origin: &str, message: &str) -> Result<()> {
    let same = Url::parse(address).is_ok_and(|url| url.origin().ascii_serialization() == origin);
    valid(same, message)
}

/// The origin of `address` when this computer's settings allow reading it.
pub fn checked_origin(config: &Config, address: &str) -> Result<String> {
    let origin = validate_address(address)?;
    let enabled = if config.sites.is_empty() { origin.starts_with("https://") } else { config.sites.contains(&origin) };
    require(enabled, 403, "This website isn’t enabled on the local server.")?;
    canonical(address, &origin, "Use a canonical origin.")?;
    Ok(origin)
}
