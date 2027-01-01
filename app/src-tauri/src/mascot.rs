//! DeckFlux's own mascots of the AI tools, drawn by `scripts/mascots.mjs`.

use std::sync::{Arc, OnceLock};

use deckflux_platform::Picture;

use crate::agents::Phase;

macro_rules! drawings {
    ($name:literal) => {
        [
            include_bytes!(concat!("../mascots/", $name, "-nodata.png")).as_slice(),
            include_bytes!(concat!("../mascots/", $name, "-idle.png")).as_slice(),
            include_bytes!(concat!("../mascots/", $name, "-working.png")).as_slice(),
            include_bytes!(concat!("../mascots/", $name, "-waiting.png")).as_slice(),
            include_bytes!(concat!("../mascots/", $name, "-done.png")).as_slice(),
        ]
    };
}

const NAMES: [&str; 3] = ["fox", "robot", "jelly"];
const DRAWINGS: [[&[u8]; 5]; 3] = [drawings!("fox"), drawings!("robot"), drawings!("jelly")];

pub fn picture(name: &str, phase: Phase) -> Option<Arc<Picture>> {
    static DECODED: [[OnceLock<Option<Arc<Picture>>>; 5]; 3] =
        [const { [const { OnceLock::new() }; 5] }; 3];
    let who = NAMES.iter().position(|n| *n == name)?;
    let state = match phase {
        Phase::NoData => 0,
        Phase::Idle => 1,
        Phase::Working => 2,
        Phase::Waiting => 3,
        Phase::Done => 4,
    };
    DECODED[who][state]
        .get_or_init(|| {
            let image = image::load_from_memory(DRAWINGS[who][state]).ok()?.into_rgba8();
            let (width, height) = image.dimensions();
            Some(Arc::new(Picture { width, height, rgba: image.into_raw() }))
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_drawing_decodes() {
        for name in NAMES {
            for phase in [Phase::NoData, Phase::Idle, Phase::Working, Phase::Waiting, Phase::Done] {
                assert!(picture(name, phase).is_some(), "{name} {phase:?}");
            }
        }
    }
}
