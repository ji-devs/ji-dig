//! What the page and the game worker tell each other. They share no memory.

use serde::{Deserialize, Serialize};

/// The player's intentions, posted at most once per page frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Controls {
    pub yaw: f32,
    pub pitch: f32,
    /// Right (+) / left (-) and forward (+) / back (-), length at most 1.
    pub move_x: f32,
    pub move_y: f32,
    pub run: bool,
    pub jump: bool,
    pub dig: bool,
    pub tool: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "to_game", rename_all = "kebab-case")]
pub enum ToGame {
    /// `t`: the page frame's time on the absolute clock, in ms.
    Controls { t: f64, controls: Controls },
    /// Lighter graphics on or off.
    Lite { on: bool },
}

/// What there is to hear.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sound {
    Stab,
    Scrape,
    Toss,
    Land,
    Brush,
    Step,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "to_page", rename_all = "kebab-case")]
pub enum ToPage {
    Progress { message: String },
    Ready,
    Error { message: String },
    /// `power`: about 1 for the shovel, less for smaller movements.
    Sound { sound: Sound, power: f32 },
    Found { artifact: usize, is_new: bool, total: usize },
}
