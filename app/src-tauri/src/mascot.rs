//! DeckFlux's own mascots, modelled and rendered by `scripts/mascots.py`.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

use deckflux_platform::Picture;

use crate::agents::Phase;

/// Two frames of each state, in the order of `slot`.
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

fn slot(phase: Phase, frame: usize) -> usize {
    let state = match phase {
        Phase::NoData => 0,
        Phase::Idle => 1,
        Phase::Working => 2,
        Phase::Waiting => 3,
        Phase::Done => 4,
    };
    state * 2 + frame % 2
}

/// Which of the two frames shows at a time. A still mascot keeps the first.
pub fn frame(phase: Phase, millis: u128) -> usize {
    let half = millis / 500;
    usize::from(match phase {
        // Idle only blinks now and then; sleep breathes slowly.
        Phase::Idle => half.is_multiple_of(8),
        Phase::NoData => !(half / 3).is_multiple_of(2),
        Phase::Working | Phase::Waiting | Phase::Done => !half.is_multiple_of(2),
    })
}

/// Every mascot with the PNG that shows it in a list.
pub fn previews() -> impl Iterator<Item = (&'static str, &'static [u8])> {
    MASCOTS.iter().map(|(name, drawings)| (*name, drawings[slot(Phase::Idle, 0)]))
}

pub fn picture(name: &str, phase: Phase, frame: usize) -> Option<Arc<Picture>> {
    type Decoded = HashMap<(usize, usize), Arc<Picture>>;
    static DECODED: OnceLock<Mutex<Decoded>> = OnceLock::new();
    let who = MASCOTS.iter().position(|(n, _)| *n == name)?;
    let which = slot(phase, frame);
    let mut decoded =
        DECODED.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = decoded.get(&(who, which)) {
        return Some(found.clone());
    }
    let image = image::load_from_memory(MASCOTS[who].1[which]).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    let picture = Arc::new(Picture { width, height, rgba: image.into_raw() });
    decoded.insert((who, which), picture.clone());
    Some(picture)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_drawing_decodes() {
        for (name, _) in previews() {
            for phase in [Phase::NoData, Phase::Idle, Phase::Working, Phase::Waiting, Phase::Done] {
                for which in 0..2 {
                    assert!(picture(name, phase, which).is_some(), "{name} {phase:?} {which}");
                }
            }
        }
        assert!(picture("nobody", Phase::Idle, 0).is_none());
    }

    #[test]
    fn working_moves_and_idle_blinks_rarely() {
        assert_eq!((frame(Phase::Working, 0), frame(Phase::Working, 500)), (0, 1));
        let blinks = (0..16).filter(|i| frame(Phase::Idle, i * 500) == 1).count();
        assert_eq!(blinks, 2);
    }
}
