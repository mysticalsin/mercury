use raw_window_handle::HasWindowHandle;

use crate::{Access, App, Display, Error, Layer, Permission, Presenting, Result, Sound};

pub fn set_dock_icon(_: &[u8]) -> Result<()> {
    Err(Error::Unsupported)
}
pub fn haptic() -> Result<()> {
    Err(Error::Unsupported)
}
pub fn presenting() -> Result<Presenting> {
    Err(Error::Unsupported)
}
pub fn reduce_transparency() -> Result<bool> {
    Err(Error::Unsupported)
}

pub fn access(_: Permission) -> Result<Access> {
    Err(Error::Unsupported)
}
pub fn request(_: Permission) -> Result<Access> {
    Err(Error::Unsupported)
}
pub fn open_settings(_: Permission) -> Result<()> {
    Err(Error::Unsupported)
}
pub fn displays() -> Result<Vec<Display>> {
    Err(Error::Unsupported)
}
pub fn frontmost() -> Result<App> {
    Err(Error::Unsupported)
}
pub fn confirm(_: &str) -> Result<bool> {
    Err(Error::Unsupported)
}
pub fn on_battery() -> Result<bool> {
    Err(Error::Unsupported)
}
pub fn float(_: &impl HasWindowHandle, _: Layer) -> Result<()> {
    Err(Error::Unsupported)
}
pub fn show(_: &impl HasWindowHandle, _: bool) -> Result<()> {
    Err(Error::Unsupported)
}
pub fn notify(_: &str, _: &str, _: &str) -> Result<()> {
    Err(Error::Unsupported)
}
pub fn withdraw(_: &str) -> Result<()> {
    Err(Error::Unsupported)
}
pub fn on_notice(_: impl Fn(String) + Send + Sync + 'static) -> Result<()> {
    Err(Error::Unsupported)
}
pub fn on_quit(_: impl Fn() -> bool + Send + Sync + 'static) -> Result<()> {
    Err(Error::Unsupported)
}

#[derive(Debug)]
pub struct Awake(());

impl Awake {
    pub fn hold(_: &str) -> Result<Self> {
        Err(Error::Unsupported)
    }
}

#[derive(Debug)]
pub struct SystemAudio(());

impl SystemAudio {
    pub fn start(_: u32, _: impl Fn(Sound) + Send + Sync + 'static) -> Result<Self> {
        Err(Error::Unsupported)
    }
}
