//! Plays sound files.

use std::{
    fs::File,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::Duration,
};

use rodio::{
    Decoder, DeviceSinkBuilder, DeviceTrait, MixerDeviceSink, Player,
    cpal::{self, traits::HostTrait},
};

use crate::ExecuteError;

/// Raised to silence what is playing.
static STOPS: AtomicU64 = AtomicU64::new(0);

fn name(device: &rodio::Device) -> Option<String> {
    Some(device.description().ok()?.name().to_string())
}

/// Names of the outputs a sound can be sent to.
pub fn sound_devices() -> Vec<String> {
    let devices = cpal::default_host().output_devices();
    devices.map(|all| all.filter_map(|d| name(&d)).collect()).unwrap_or_default()
}

fn open(device: &str) -> Result<MixerDeviceSink, ExecuteError> {
    if device.is_empty() {
        return Ok(DeviceSinkBuilder::open_default_sink()?);
    }
    let found = cpal::default_host()
        .output_devices()?
        .find(|d| name(d).as_deref() == Some(device))
        .ok_or("error.noDevice")?;
    Ok(DeviceSinkBuilder::from_device(found)?.open_stream()?)
}

/// Starts playing and returns; nothing stays loaded once the sound has ended.
pub fn play(path: &str, device: &str) -> Result<(), ExecuteError> {
    if path.is_empty() {
        STOPS.fetch_add(1, Ordering::Relaxed);
        return Ok(());
    }
    // Reject UNC and device paths before even asking Windows for metadata.
    #[cfg(windows)]
    if path.starts_with(['\\', '/']) && path[1..].starts_with(['\\', '/']) {
        return Err("error.noFile".into());
    }
    // Read the file first, so a wrong one is reported (and non-files are never opened).
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return Err("error.noFile".into());
    }
    let file = File::open(path).map_err(|_| "error.noFile")?;
    let source = Decoder::try_from(file).map_err(|_| "error.notSound")?;
    let device = device.to_string();
    let stops = STOPS.load(Ordering::Relaxed);
    // The output has to live on the thread that opened it.
    let (report, opened) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let sink = match open(&device) {
            Ok(sink) => sink,
            Err(e) => return drop(report.send(Err(e))),
        };
        let _ = report.send(Ok(()));
        let player = Player::connect_new(sink.mixer());
        player.append(source);
        while !player.empty() && STOPS.load(Ordering::Relaxed) == stops {
            thread::sleep(Duration::from_millis(50));
        }
    });
    opened.recv()?
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only refusals are tested: anything else would be heard.
    #[test]
    fn refuses_what_it_cannot_play() {
        assert_eq!(play("no-such-file.wav", "").unwrap_err().to_string(), "error.noFile");
        let text = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        assert_eq!(play(text, "").unwrap_err().to_string(), "error.notSound");
    }
}
