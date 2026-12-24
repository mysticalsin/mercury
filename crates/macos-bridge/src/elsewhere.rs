use raw_window_handle::HasWindowHandle;

use crate::{Access, App, Display, Error, Layer, Permission, Presenting, Result, Sound, Spoken, SystemVoice};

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
pub fn can_confirm() -> bool {
    false
}
pub fn confirm(_: &str) -> Result<bool> {
    Err(Error::Unsupported)
}
pub fn stay_at_work(_: &str) -> Result<()> {
    Err(Error::Unsupported)
}
pub fn on_battery() -> Result<bool> {
    Err(Error::Unsupported)
}
pub fn microphone_in_use() -> Result<bool> {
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
pub struct Microphone(());

impl Microphone {
    pub fn start(_: impl Fn(u32, Sound) + Send + Sync + 'static) -> Result<Self> {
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

pub fn speech_allow() -> Result<()> {
    Err(Error::Unsupported)
}
pub fn speech_ready(_: &str) -> Result<()> {
    Err(Error::Unsupported)
}
pub fn speech_languages() -> Result<Vec<String>> {
    Err(Error::Unsupported)
}
pub fn voices() -> Result<Vec<SystemVoice>> {
    Err(Error::Unsupported)
}

#[derive(Debug)]
pub struct Recognizing(());

impl Recognizing {
    pub fn start(_: &str, _: impl Fn(Spoken) + Send + Sync + 'static) -> Result<Self> {
        Err(Error::Unsupported)
    }
    pub fn finish(&self) {}
}

#[derive(Debug)]
pub struct Synthesizer(());

impl Synthesizer {
    pub fn new() -> Result<Self> {
        Err(Error::Unsupported)
    }
    pub fn say(&self, _: &str, _: &str, _: u32) {}
    pub fn speaking(&self) -> bool {
        false
    }
    pub fn pause(&self) {}
    pub fn resume(&self) {}
    pub fn stop(&self) {}
}

pub fn read_words(_: &[u8]) -> Result<String> {
    Err(Error::Unsupported)
}
pub fn read_pages(_: &[u8]) -> Result<String> {
    Err(Error::Unsupported)
}
