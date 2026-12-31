use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

/// Something on a deck that an action can be bound to. Indices start at 0,
/// left to right and top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Control {
    Key(u8),
    KnobPress(u8),
    KnobLeft(u8),
    KnobRight(u8),
    StripTap(u8),
    /// A screen beside the keys that cannot be pressed.
    Side(u8),
    SwipeLeft,
    SwipeRight,
}

impl fmt::Display for Control {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Key(i) => write!(f, "key:{i}"),
            Self::KnobPress(i) => write!(f, "knob-press:{i}"),
            Self::KnobLeft(i) => write!(f, "knob-left:{i}"),
            Self::KnobRight(i) => write!(f, "knob-right:{i}"),
            Self::StripTap(i) => write!(f, "strip-tap:{i}"),
            Self::Side(i) => write!(f, "side:{i}"),
            Self::SwipeLeft => f.write_str("swipe-left"),
            Self::SwipeRight => f.write_str("swipe-right"),
        }
    }
}

impl FromStr for Control {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let error = || format!("unknown control: {s}");
        match s {
            "swipe-left" => return Ok(Self::SwipeLeft),
            "swipe-right" => return Ok(Self::SwipeRight),
            _ => {}
        }
        let (kind, index) = s.split_once(':').ok_or_else(error)?;
        let index = index.parse().map_err(|_| error())?;
        match kind {
            "key" => Ok(Self::Key(index)),
            "knob-press" => Ok(Self::KnobPress(index)),
            "knob-left" => Ok(Self::KnobLeft(index)),
            "knob-right" => Ok(Self::KnobRight(index)),
            "strip-tap" => Ok(Self::StripTap(index)),
            "side" => Ok(Self::Side(index)),
            _ => Err(error()),
        }
    }
}

impl From<Control> for String {
    fn from(control: Control) -> Self {
        control.to_string()
    }
}

impl TryFrom<String> for Control {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}
