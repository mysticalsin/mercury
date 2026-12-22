//! Connectable apps, their credentials and remote MCP servers.

#![forbid(unsafe_code)]

pub mod connections;
pub mod directory;
pub mod error;
pub mod http;
pub mod mcp;
pub mod oauth;
mod request;

pub use connections::{
    Answer, Apps, Connection, Disconnected, Place, Settings, SignIn, Started, Status,
};
pub use directory::{App, Auth, Catalog, Field, FieldKind, Kind, Method};
pub use error::{Error, Result};
