//! Windows Core Audio: microphone mute, per-program volume and the default output.

use ::windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::CloseHandle,
        Media::Audio::{
            DEVICE_STATE_ACTIVE, EDataFlow, Endpoints::IAudioEndpointVolume, IAudioSessionControl2,
            IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume,
            MMDeviceEnumerator, eCapture, eCommunications, eConsole, eMultimedia, eRender,
        },
        System::{
            Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, STGM_READ},
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
    },
    core::{Interface, PCWSTR, PWSTR},
};
use com_policy_config::{IPolicyConfig, PolicyConfigClient};
use deckflux_core::{Microphone, Volume};

use crate::ExecuteError;

fn enumerator() -> Result<IMMDeviceEnumerator, ExecuteError> {
    // SAFETY: COM calls with valid arguments. Initialising a thread twice is
    // harmless, and the threads that call this live as long as the program.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        Ok(CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?)
    }
}

fn active(flow: EDataFlow) -> Result<Vec<IMMDevice>, ExecuteError> {
    let enumerator = enumerator()?;
    // SAFETY: COM calls on interfaces we own, indices within the count.
    unsafe {
        let devices = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        (0..devices.GetCount()?).map(|i| Ok(devices.Item(i)?)).collect()
    }
}

/// Whether the default device of this kind is muted.
fn muted(flow: EDataFlow) -> Result<bool, ExecuteError> {
    // SAFETY: COM calls on interfaces we own.
    unsafe {
        let device = enumerator()?.GetDefaultAudioEndpoint(flow, eConsole)?;
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
        Ok(volume.GetMute()?.as_bool())
    }
}

pub fn output_muted() -> Result<bool, ExecuteError> {
    muted(eRender)
}

pub fn microphone_muted() -> Result<bool, ExecuteError> {
    muted(eCapture)
}

pub fn program_muted(program: &str) -> Result<bool, ExecuteError> {
    let wanted = program.to_lowercase();
    let found = sessions()?.into_iter().find(|s| s.name == wanted);
    // SAFETY: a COM call on an interface we own.
    Ok(match found {
        Some(session) => unsafe { session.volume.GetMute()?.as_bool() },
        None => false,
    })
}

/// Volume in percent and whether muted, of the default speakers.
pub fn output_level() -> Result<(u8, bool), ExecuteError> {
    // SAFETY: COM calls on interfaces we own.
    unsafe {
        let device = enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
        let level = volume.GetMasterVolumeLevelScalar()?;
        Ok(((level * 100.0).round() as u8, volume.GetMute()?.as_bool()))
    }
}

/// The same for one program, if it is playing sound.
pub fn program_level(program: &str) -> Result<Option<(u8, bool)>, ExecuteError> {
    let wanted = program.to_lowercase();
    let Some(session) = sessions()?.into_iter().find(|s| s.name == wanted) else {
        return Ok(None);
    };
    // SAFETY: COM calls on an interface we own.
    unsafe {
        let level = session.volume.GetMasterVolume()?;
        Ok(Some(((level * 100.0).round() as u8, session.volume.GetMute()?.as_bool())))
    }
}

/// The default output's volume control.
fn output_volume() -> Result<IAudioEndpointVolume, ExecuteError> {
    // SAFETY: COM calls on interfaces we own.
    unsafe {
        let device = enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole)?;
        Ok(device.Activate(CLSCTX_ALL, None)?)
    }
}

/// The default microphone's gain control.
fn input_volume() -> Result<IAudioEndpointVolume, ExecuteError> {
    // SAFETY: COM calls on interfaces we own.
    unsafe {
        let device = enumerator()?.GetDefaultAudioEndpoint(eCapture, eConsole)?;
        Ok(device.Activate(CLSCTX_ALL, None)?)
    }
}

/// Changes the default output's volume by `delta`, where 1 is the whole scale.
pub fn adjust_output(delta: f32) -> Result<(), ExecuteError> {
    // SAFETY: COM calls on an interface we own; a null event context is allowed.
    unsafe {
        let volume = output_volume()?;
        let level = volume.GetMasterVolumeLevelScalar()?;
        volume.SetMasterVolumeLevelScalar((level + delta).clamp(0.0, 1.0), std::ptr::null())?;
    }
    Ok(())
}

/// The microphone's gain in percent and whether it is muted.
pub fn input_level() -> Result<(u8, bool), ExecuteError> {
    // SAFETY: COM calls on an interface we own.
    unsafe {
        let volume = input_volume()?;
        let level = volume.GetMasterVolumeLevelScalar()?;
        Ok(((level * 100.0).round() as u8, volume.GetMute()?.as_bool()))
    }
}

/// Changes the microphone's gain by `delta`, never touching its mute state.
pub fn adjust_input(delta: f32) -> Result<(), ExecuteError> {
    // SAFETY: COM calls on an interface we own; a null event context is allowed.
    unsafe {
        let volume = input_volume()?;
        let level = volume.GetMasterVolumeLevelScalar()?;
        volume.SetMasterVolumeLevelScalar((level + delta).clamp(0.0, 1.0), std::ptr::null())?;
    }
    Ok(())
}

/// Changes the volume of every sound session of `program`.
pub fn adjust_program(program: &str, delta: f32) -> Result<(), ExecuteError> {
    let wanted = program.to_lowercase();
    let all = sessions()?;
    let found: Vec<_> = all.iter().filter(|s| s.name == wanted).collect();
    if found.is_empty() {
        return Err(format!("error.notPlaying|{program}").into());
    }
    // SAFETY: COM calls on interfaces we own; a null event context is allowed.
    unsafe {
        for session in found {
            let level = session.volume.GetMasterVolume()?;
            session.volume.SetMasterVolume((level + delta).clamp(0.0, 1.0), std::ptr::null())?;
        }
    }
    Ok(())
}

/// A program that is playing sound, for the mixer dial.
#[derive(Clone, Debug)]
pub struct SoundProgram {
    pub name: String,
    pub path: String,
    pub volume: u8,
    pub muted: bool,
}

/// Programs that are playing sound right now, by name.
pub fn sound_programs() -> Result<Vec<SoundProgram>, ExecuteError> {
    let mut out: Vec<SoundProgram> = Vec::new();
    for session in sessions()? {
        if out.iter().any(|p| p.name == session.name) {
            continue;
        }
        // SAFETY: COM calls on interfaces we own.
        unsafe {
            let level = session.volume.GetMasterVolume()?;
            let muted = session.volume.GetMute()?.as_bool();
            out.push(SoundProgram {
                name: session.name.clone(),
                path: session.path.clone(),
                volume: (level * 100.0).round() as u8,
                muted,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Mutes or unmutes every microphone, so no program keeps listening on another one.
pub fn microphone(command: Microphone) -> Result<(), ExecuteError> {
    let enumerator = enumerator()?;
    // SAFETY: COM calls on interfaces we own; a null event context is allowed.
    unsafe {
        let mute = match command {
            Microphone::Mute => true,
            Microphone::Unmute => false,
            Microphone::Toggle => {
                let main = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole)?;
                let volume: IAudioEndpointVolume = main.Activate(CLSCTX_ALL, None)?;
                !volume.GetMute()?.as_bool()
            }
        };
        for device in active(eCapture)? {
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            volume.SetMute(mute, std::ptr::null())?;
        }
    }
    Ok(())
}

struct Session {
    /// The file name of the program, lower case.
    name: String,
    /// The full path of the program, to read its icon.
    path: String,
    volume: ISimpleAudioVolume,
}

/// The programs that currently have a sound session, with their volume controls.
fn sessions() -> Result<Vec<Session>, ExecuteError> {
    let mut out = Vec::new();
    for device in active(eRender)? {
        // SAFETY: COM calls on interfaces we own, indices within the count.
        unsafe {
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for i in 0..sessions.GetCount()? {
                let control = sessions.GetSession(i)?;
                let process = control.cast::<IAudioSessionControl2>()?.GetProcessId()?;
                if let Some(path) = process_path(process) {
                    let name = path.rsplit('\\').next().unwrap_or(&path).to_lowercase();
                    out.push(Session { name, path, volume: control.cast()? });
                }
            }
        }
    }
    Ok(out)
}

/// The full path of a running program.
pub(crate) fn process_path(id: u32) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer outlives the call and `length` is its size; the handle
    // is closed right after use.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        result.ok()?;
    }
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}

/// The file name of a running program, for example `spotify.exe`.
pub(crate) fn process_name(id: u32) -> Option<String> {
    process_path(id).and_then(|path| path.rsplit('\\').next().map(str::to_lowercase))
}

/// Programs whose volume can be changed right now.
pub fn programs() -> Result<Vec<String>, ExecuteError> {
    let mut names: Vec<String> = sessions()?.into_iter().map(|s| s.name).collect();
    names.sort();
    names.dedup();
    Ok(names)
}

pub fn program_volume(program: &str, command: Volume, step: u8) -> Result<(), ExecuteError> {
    let wanted = program.to_lowercase();
    let all = sessions()?;
    let found: Vec<_> = all.iter().filter(|s| s.name == wanted).collect();
    if found.is_empty() {
        return Err(format!("error.notPlaying|{program}").into());
    }
    // SAFETY: COM calls on interfaces we own; a null event context is allowed.
    unsafe {
        // A program may have several sessions; keep them together.
        let mute = !found[0].volume.GetMute()?.as_bool();
        let level = found[0].volume.GetMasterVolume()?;
        for session in &found {
            match command {
                Volume::Mute => session.volume.SetMute(mute, std::ptr::null())?,
                Volume::Up => session.volume.SetMasterVolume(
                    (level + f32::from(step) / 100.0).min(1.0),
                    std::ptr::null(),
                )?,
                Volume::Down => session.volume.SetMasterVolume(
                    (level - f32::from(step) / 100.0).max(0.0),
                    std::ptr::null(),
                )?,
            }
        }
    }
    Ok(())
}

fn friendly_name(device: &IMMDevice) -> Result<String, ExecuteError> {
    // SAFETY: the friendly name property is a wide string.
    unsafe {
        let value = device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?;
        Ok(value.Anonymous.Anonymous.Anonymous.pwszVal.to_string()?)
    }
}

fn id(device: &IMMDevice) -> Result<String, ExecuteError> {
    // SAFETY: GetId returns a null-terminated string.
    unsafe { Ok(device.GetId()?.to_string()?) }
}

/// Names of the speakers and headphones that are plugged in.
pub fn outputs() -> Result<Vec<String>, ExecuteError> {
    active(eRender)?.iter().map(friendly_name).collect()
}

/// Names of the microphones that are plugged in.
pub fn inputs() -> Result<Vec<String>, ExecuteError> {
    active(eCapture)?.iter().map(friendly_name).collect()
}

pub fn next_output(names: &[String]) -> Result<(), ExecuteError> {
    next_default(eRender, names)
}

pub fn next_input(names: &[String]) -> Result<(), ExecuteError> {
    next_default(eCapture, names)
}

/// Makes the next of `names` the default device: one name always selects it,
/// several are cycled through. Names that are not plugged in are skipped.
fn next_default(flow: EDataFlow, names: &[String]) -> Result<(), ExecuteError> {
    let devices = active(flow)?;
    let plugged: Vec<(String, &IMMDevice)> =
        devices.iter().map(|d| Ok((friendly_name(d)?, d))).collect::<Result<_, ExecuteError>>()?;
    let wanted: Vec<&IMMDevice> = names
        .iter()
        .filter_map(|name| plugged.iter().find(|(n, _)| n == name).map(|(_, d)| *d))
        .collect();
    // SAFETY: COM calls on interfaces we own.
    let current = id(&unsafe { enumerator()?.GetDefaultAudioEndpoint(flow, eConsole)? })?;
    let mut after = 0;
    for (i, device) in wanted.iter().enumerate() {
        if id(device)? == current {
            after = i + 1;
        }
    }
    let Some(target) = wanted.get(after % wanted.len().max(1)) else {
        return Err("error.noDevice".into());
    };
    let target: Vec<u16> = id(target)?.encode_utf16().chain([0]).collect();
    // SAFETY: the id is null-terminated and outlives the calls. IPolicyConfig is
    // undocumented, so a Windows update could make this fail.
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&PolicyConfigClient, None, CLSCTX_ALL)?;
        for role in [eConsole, eMultimedia, eCommunications] {
            policy.SetDefaultEndpoint(PCWSTR(target.as_ptr()), role)?;
        }
    }
    Ok(())
}
