//! Tries the parts of the bridge that nothing else can prove away from a Mac. See docs/MAC-CHECK.md.
//! macOS asks on behalf of the app this runs in, which is Terminal.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use macos_bridge::{Awake, Error, Permission, Sound, SystemAudio};

const RATE: u32 = 16_000;

fn main() -> Result<(), Error> {
    for display in macos_bridge::displays()? {
        println!("{}: {:?}, menu bar {}, notch {:?}", display.name, display.frame, display.menu_bar, display.notch);
    }
    println!("In front: {}", macos_bridge::frontmost()?.name);
    println!("On battery: {}", macos_bridge::on_battery()?);
    for permission in [Permission::Microphone, Permission::ScreenRecording, Permission::Accessibility, Permission::FullDiskAccess] {
        println!("{permission:?}: {:?}", macos_bridge::access(permission)?);
    }
    println!("Touch ID or password: {}", if macos_bridge::confirm("check that Mercury can ask")? { "confirmed" } else { "cancelled" });

    let _awake = Awake::hold("Mercury is checking the sound")?;
    println!("Play something now. Listening for five seconds.");
    let heard = Arc::new(Mutex::new((0usize, 0f32)));
    let sink = heard.clone();
    {
        let _audio = SystemAudio::start(RATE, move |sound| match sound {
            Sound::Samples(samples) => {
                let mut heard = sink.lock().unwrap();
                heard.0 += samples.len();
                heard.1 = samples.iter().fold(heard.1, |peak, sample| peak.max(sample.abs()));
            }
            Sound::Stopped(reason) => println!("macOS stopped the sound: {reason}"),
        })?;
        std::thread::sleep(Duration::from_secs(5));
    }
    let (samples, peak) = *heard.lock().unwrap();
    println!("Heard {:.1} seconds, loudest sample {peak:.2}", samples as f32 / RATE as f32);
    Ok(())
}
