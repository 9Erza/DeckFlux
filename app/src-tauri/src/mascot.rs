//! DeckFlux's own mascots, modelled and rendered by `scripts/mascots.py`, their
//! movement, and the user's own pictures from the `mascots` folder.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::Duration,
};

use deckflux_platform::Picture;
use image::{AnimationDecoder, RgbaImage, imageops::FilterType};

use crate::agents::Phase;

/// Two drawings of each state, in the order of `slot`.
type Drawings = [&'static [u8]; 10];

macro_rules! mascots {
    ($($name:literal),+) => {
        const MASCOTS: &[(&str, Drawings)] = &[$((
            $name,
            mascots!(@ $name, "nodata-0", "nodata-1", "idle-0", "idle-1", "working-0",
                "working-1", "waiting-0", "waiting-1", "done-0", "done-1"),
        )),+];
    };
    (@ $name:literal, $($file:literal),+) => {
        [$(include_bytes!(concat!("../mascots/", $name, "-", $file, ".png")).as_slice()),+]
    };
}

mascots!(
    "pixel_buddy",
    "code_cloud",
    "cat",
    "cat_black",
    "cat_grey",
    "cat_chonk",
    "cat_hacker",
    "shiba",
    "puppy",
    "capybara",
    "panda",
    "frog",
    "penguin",
    "axolotl",
    "fox",
    "blob",
    "cloud",
    "ghost",
    "jelly",
    "robot",
    "terminal",
    "voxel"
);

const CUSTOM: &str = "custom:";
const STATES: [&str; 5] = ["nodata", "idle", "working", "waiting", "done"];
/// A picture of the user's larger than this, or longer, is cut short.
const FILE_LIMIT: u64 = 8 * 1024 * 1024;
const FRAME_LIMIT: usize = 120;
const SIDE: u32 = 128;

fn state(phase: Phase) -> usize {
    match phase {
        Phase::NoData => 0,
        Phase::Idle => 1,
        Phase::Working => 2,
        Phase::Waiting => 3,
        Phase::Done => 4,
    }
}

/// Where the picture sits in its place, in thousandths of the place's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pose {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub const STILL: Pose = Pose { x: 0, y: 0, width: 1000, height: 1000 };

/// How long one step of the movement lasts: short, so that it glides. The
/// movement itself is slow.
pub fn step(phase: Phase) -> Duration {
    Duration::from_millis(match phase {
        Phase::Working | Phase::Waiting | Phase::Done => 33,
        Phase::Idle | Phase::NoData => 60,
    })
}

/// A sleeper only breathes, which needs few frames.
pub const SLEEPING: Duration = Duration::from_millis(200);

/// Rises from nothing and settles again between `from` and `from + long`.
fn once(t: f32, from: f32, long: f32) -> f32 {
    if t < from || t > from + long {
        return 0.0;
    }
    ((t - from) / long * std::f32::consts::PI).sin().powi(2)
}

/// Each state is a little scene of several movements with rests between them.
/// The feet stay on the ground unless it hops.
pub fn pose(phase: Phase, millis: u128) -> Pose {
    let step = step(phase).as_millis();
    let t = ((millis / step) * step % 3_600_000) as f32 / 1000.0;
    let wave = |period: f32| (t / period * std::f32::consts::TAU).sin();
    // Sideways, off the ground, taller.
    let (x, lift, tall) = match phase {
        Phase::NoData => (0.0, 0.0, 0.03 * wave(5.0)),
        Phase::Idle => {
            // Breathe, look one way, rest, hop, look the other way, stretch.
            let t = t % 16.0;
            let look = once(t, 4.0, 2.4) - once(t, 10.5, 2.4);
            let lift = 0.06 * once(t, 8.0, 0.8);
            (0.035 * look, lift, 0.018 * wave(4.0) + 0.05 * once(t, 14.0, 1.6))
        }
        Phase::Working => {
            // Busy for a while, then a moment to think.
            let t = t % 9.0;
            let think = once(t, 6.0, 3.0);
            (0.025 * think, 0.0, 0.022 * wave(1.8) + 0.035 * think)
        }
        Phase::Waiting => {
            // Two soft hops, then it looks at you and waits.
            let t = t % 4.0;
            let lift = 0.085 * (once(t, 0.0, 0.8) + once(t, 0.9, 0.8));
            (0.0, lift, 0.02 * wave(2.0))
        }
        Phase::Done => {
            // A happy hop, a sway, a rest.
            let t = t % 6.0;
            let sway = once(t, 1.6, 1.2) - once(t, 2.8, 1.2);
            (0.035 * sway, 0.08 * once(t, 0.2, 1.0), 0.02 * wave(3.0))
        }
    };
    // Room above for the hop.
    let (height, width) = (0.88 + tall, 0.92 - tall * 0.6);
    // Steps of about half a pixel on a screen: a smaller move is not seen, and
    // an unchanged picture costs nothing to keep.
    let part = |value: f32| (value * 200.0).round() as i32 * 5;
    Pose {
        x: part((1.0 - width) / 2.0 + x),
        y: part((1.0 - height - lift).max(0.0)),
        width: part(width),
        height: part(height),
    }
}

/// Which of the two drawings shows: typing hands with pauses, a blink, a breath.
fn drawing(phase: Phase, millis: u128) -> usize {
    usize::from(match phase {
        Phase::Idle => millis % 4300 < 180,
        Phase::NoData => millis / 2000 % 2 == 1,
        // The hands rest while it thinks.
        Phase::Working => millis % 9000 < 6000 && millis / 400 % 2 == 1,
        Phase::Waiting => millis / 900 % 2 == 1,
        Phase::Done => millis % 6000 < 2400 && millis / 500 % 2 == 1,
    })
}

/// Frames of a user's picture with how many milliseconds each shows.
type Frames = Vec<(Arc<Picture>, u128)>;

#[derive(Default)]
struct Cache {
    folder: PathBuf,
    own: HashMap<(usize, usize), Arc<Picture>>,
    custom: HashMap<(String, usize), Frames>,
}

fn cache() -> MutexGuard<'static, Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Where the user puts mascots of their own.
pub fn set_folder(folder: PathBuf) {
    cache().folder = folder;
}

fn picture_of(image: RgbaImage) -> Arc<Picture> {
    let (width, height) = image.dimensions();
    Arc::new(Picture { width, height, rgba: image.into_raw() })
}

/// The mascot as it looks at `millis`, and where it sits. `still` holds it.
pub fn picture(
    name: &str,
    phase: Phase,
    millis: u128,
    still: bool,
) -> Option<(Arc<Picture>, Pose)> {
    let millis = if still { 1000 } else { millis };
    let pose = if still { STILL } else { pose(phase, millis) };
    if let Some(folder) = name.strip_prefix(CUSTOM) {
        let frames = custom(folder, state(phase))?;
        let total: u128 = frames.iter().map(|(_, long)| long).sum();
        let mut at = if still { 0 } else { millis % total.max(1) };
        let found = frames.iter().find(|(_, long)| {
            let here = at < *long;
            at = at.saturating_sub(*long);
            here
        });
        let (picture, _) = found.or(frames.first())?;
        // An animation moves by itself.
        return Some((picture.clone(), if frames.len() > 1 { STILL } else { pose }));
    }
    let who = MASCOTS.iter().position(|(n, _)| *n == name)?;
    let which = state(phase) * 2 + if still { 0 } else { drawing(phase, millis) };
    if let Some(found) = cache().own.get(&(who, which)) {
        return Some((found.clone(), pose));
    }
    let image = image::load_from_memory(MASCOTS[who].1[which]).ok()?.into_rgba8();
    let picture = picture_of(image);
    cache().own.insert((who, which), picture.clone());
    Some((picture, pose))
}

fn custom(name: &str, which: usize) -> Option<Frames> {
    // A name from a profile must stay inside the folder.
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
        return None;
    }
    let key = (name.to_string(), which);
    let folder = {
        let cache = cache();
        if let Some(found) = cache.custom.get(&key) {
            return (!found.is_empty()).then(|| found.clone());
        }
        cache.folder.join(name)
    };
    let frames = load(&folder, STATES[which]).or_else(|| load(&folder, "idle")).unwrap_or_default();
    cache().custom.insert(key, frames.clone());
    (!frames.is_empty()).then_some(frames)
}

/// `<state>.gif` or `<state>.png`, fitted into a square.
fn load(folder: &Path, state: &str) -> Option<Frames> {
    let open = |extension: &str| {
        let path = folder.join(format!("{state}.{extension}"));
        let small = fs::metadata(&path).is_ok_and(|m| m.len() <= FILE_LIMIT);
        small.then(|| fs::read(path).ok()).flatten()
    };
    let fit = |image: image::DynamicImage| {
        let scaled = image.resize(SIDE, SIDE, FilterType::Triangle).into_rgba8();
        let mut square = RgbaImage::new(SIDE, SIDE);
        let (x, y) = ((SIDE - scaled.width()) / 2, SIDE - scaled.height());
        image::imageops::overlay(&mut square, &scaled, x.into(), y.into());
        picture_of(square)
    };
    if let Some(bytes) = open("gif") {
        let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).ok()?;
        let frames: Vec<_> = decoder
            .into_frames()
            .take(FRAME_LIMIT)
            .map_while(Result::ok)
            .map(|frame| {
                let (up, down) = frame.delay().numer_denom_ms();
                let long = u128::from(up / down.max(1)).max(20);
                (fit(image::DynamicImage::ImageRgba8(frame.into_buffer())), long)
            })
            .collect();
        return (!frames.is_empty()).then_some(frames);
    }
    let image = image::load_from_memory(&open("png")?).ok()?;
    Some(vec![(fit(image), 1000)])
}

/// Every mascot with the PNG that shows it in a list: DeckFlux's own, then the
/// user's, whose pictures are read anew.
pub fn previews() -> Vec<(String, Vec<u8>)> {
    let mut list: Vec<(String, Vec<u8>)> =
        MASCOTS.iter().map(|(name, drawings)| (name.to_string(), drawings[2].to_vec())).collect();
    let folder = {
        let mut cache = cache();
        cache.custom.clear();
        cache.folder.clone()
    };
    let mut names: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    for name in names {
        let Some(frames) = custom(&name, 1) else { continue };
        let Some(image) = frames
            .first()
            .and_then(|(p, _)| RgbaImage::from_raw(p.width, p.height, p.rgba.clone()))
        else {
            continue;
        };
        let mut png = std::io::Cursor::new(Vec::new());
        if image.write_to(&mut png, image::ImageFormat::Png).is_ok() {
            list.push((format!("{CUSTOM}{name}"), png.into_inner()));
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHASES: [Phase; 5] =
        [Phase::NoData, Phase::Idle, Phase::Working, Phase::Waiting, Phase::Done];

    #[test]
    fn every_drawing_decodes() {
        for (name, _) in MASCOTS {
            for phase in PHASES {
                for millis in [0, 1700, 340, 170] {
                    assert!(picture(name, phase, millis, false).is_some(), "{name} {phase:?}");
                }
            }
        }
        assert!(picture("nobody", Phase::Idle, 0, false).is_none());
    }

    #[test]
    fn moves_smoothly_and_stays_in_its_place() {
        for phase in PHASES {
            let poses: Vec<Pose> = (0..600).map(|i| pose(phase, i * 33)).collect();
            assert!(poses.windows(2).any(|w| w[0] != w[1]), "{phase:?} never moves");
            for (a, b) in poses.iter().zip(&poses[1..]) {
                assert!(
                    (a.y - b.y).abs() <= 20 && (a.x - b.x).abs() <= 6,
                    "{phase:?} jumps {a:?} {b:?}"
                );
                assert!(a.y >= 0 && a.y + a.height <= 1001 && a.x >= 0 && a.x + a.width <= 1000);
            }
        }
        let blinks = (0..4300).step_by(90).filter(|at| drawing(Phase::Idle, *at) == 1).count();
        assert_eq!(blinks, 2);
    }

    #[test]
    fn reads_a_users_mascot_and_stays_in_the_folder() {
        let root = std::env::temp_dir().join(format!("deckflux-mascots-{}", std::process::id()));
        let mine = root.join("mine");
        fs::create_dir_all(&mine).unwrap();
        RgbaImage::new(20, 10).save(mine.join("idle.png")).unwrap();
        set_folder(root.clone());
        let listed = previews();
        assert_eq!(listed.last().unwrap().0, "custom:mine");
        // A state without its own picture shows the idle one.
        let (shown, _) = picture("custom:mine", Phase::Waiting, 0, false).unwrap();
        assert_eq!((shown.width, shown.height), (SIDE, SIDE));
        assert!(picture("custom:..", Phase::Idle, 0, false).is_none());
        assert!(picture("custom:a/b", Phase::Idle, 0, false).is_none());
        fs::remove_dir_all(root).unwrap();
    }
}
