use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use serde_json::json;

use crate::{
    Action, ActionRef, Config, Control, Controls, DialFunction, DialMode, Gauge, Profile,
    ROOT_FOLDER, Stat,
};

/// How long a key has to be held for its second action.
const LONG_PRESS: Duration = Duration::from_millis(500);

/// How soon the second press of a double press has to follow.
const DOUBLE_PRESS: Duration = Duration::from_millis(300);

/// Actions in order, each with the delay in milliseconds before it.
pub type Actions = Vec<(u64, Action)>;

/// What a live tile shows right now.
#[derive(Clone, Debug, PartialEq)]
pub enum Tile {
    Clock {
        seconds: bool,
        date: bool,
        zone: String,
        no_occasions: bool,
    },
    /// Time left for a countdown, time passed for a stopwatch.
    Timer {
        time: Duration,
        /// Zero for a stopwatch.
        length: Duration,
        done: bool,
        /// In the break between two countdowns.
        rest: bool,
    },
    Monitor {
        source: Stat,
        gauge: Gauge,
        warn: Option<u32>,
        alarm: Option<u32>,
    },
    Counter(u32),
    /// Read from outside: the action says where from.
    Feed(Action),
}

#[derive(Clone, Copy)]
enum Stopwatch {
    Running(Instant),
    Stopped(Duration),
}

/// What a dial shows and does right now.
#[derive(Clone, Debug, PartialEq)]
pub struct DialView {
    pub mode: DialMode,
    /// The open mode, from zero.
    pub index: usize,
    pub count: usize,
    /// Names the dial across profiles and folders, for the platform's own state.
    pub key: String,
    /// Set while the mode is a timer.
    pub timer: Option<DialTimer>,
    /// The night hours are on, so a brightness turn changes the night level.
    pub night: bool,
}

/// A dial timer's state to show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialTimer {
    /// Time left, or the preset while it is not running.
    pub left: Duration,
    /// The whole preset.
    pub total: Duration,
    pub running: bool,
    pub done: bool,
}

#[derive(Clone, Copy)]
struct DialTimerState {
    minutes: u32,
    /// Time left while paused; `None` is the whole preset.
    left: Option<Duration>,
    started: Option<Instant>,
}

impl DialTimerState {
    fn new() -> Self {
        Self { minutes: 5, left: None, started: None }
    }
}

/// A key that is down and still waiting to become a press or a hold.
struct Held {
    control: Control,
    since: Instant,
    press: Option<ActionRef>,
    hold: ActionRef,
}

/// A first press that may still turn out to be half of a double press.
struct Waiting {
    control: Control,
    since: Instant,
    press: Option<ActionRef>,
}

/// Where one deck is: its open folders and the presses in flight.
#[derive(Default)]
struct View {
    folders: Vec<String>,
    held: Vec<Held>,
    waiting: Vec<Waiting>,
    /// The profile to go back to after one that a program brought up.
    home: Option<String>,
}

/// How long a timer counts; zero makes it a stopwatch.
fn countdown(minutes: u32, seconds: u32) -> Duration {
    Duration::from_secs(u64::from(minutes) * 60 + u64::from(seconds))
}

/// Tracks the visible profile and folder and turns presses into actions.
pub struct Engine {
    config: Config,
    /// The hour of the day, told by the host.
    hour: u8,
    /// Of the deck named by `config.deck`.
    view: View,
    /// Of the other decks.
    parked: HashMap<String, View>,
    /// Buttons whose toggle runs its second action next.
    toggled: HashSet<String>,
    /// Timers that are not at zero.
    timers: HashMap<String, Stopwatch>,
    counts: HashMap<String, u32>,
    /// Sounds that running countdowns still owe, by button.
    alarms: HashMap<String, Alarm>,
    /// The open mode of each dial.
    dial_modes: HashMap<String, usize>,
    /// When each dial was last turned, for acceleration.
    last_turn: HashMap<String, Instant>,
    /// Countdowns of dials set to the timer function.
    dial_timers: HashMap<String, DialTimerState>,
}

struct Alarm {
    due: Instant,
    sound: String,
    /// Lengths of the countdown and of the rest; without a rest it rings once.
    length: Duration,
    rest: Duration,
    resting: bool,
}

impl Engine {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            hour: 12,
            view: View::default(),
            parked: HashMap::new(),
            toggled: HashSet::new(),
            timers: HashMap::new(),
            counts: HashMap::new(),
            alarms: HashMap::new(),
            dial_modes: HashMap::new(),
            last_turn: HashMap::new(),
            dial_timers: HashMap::new(),
        }
    }

    pub fn set_hour(&mut self, hour: u8) {
        self.hour = hour;
    }

    /// Changes the brightness that is lit now: the night one during the night.
    fn nudge_brightness(&mut self, delta: i32) {
        let night = self.config.is_night(self.hour);
        let level = match &mut self.config.night {
            Some(n) if night => &mut n.brightness,
            _ => &mut self.config.brightness,
        };
        // Never fully dark, or the deck looks broken.
        *level = (i32::from(*level) + delta).clamp(5, 100) as u8;
    }

    /// Makes `id` the deck that input, drawing and the editor refer to. A deck
    /// seen for the first time starts with the profile of the one before.
    pub fn select_deck(&mut self, id: &str) {
        match self.config.deck.replace(id.to_string()) {
            Some(before) if before != id => {
                let profile = self.config.active_profile.clone();
                self.config.decks.insert(before.clone(), profile);
                let view = self.parked.remove(id).unwrap_or_default();
                self.parked.insert(before, std::mem::replace(&mut self.view, view));
                if let Some(profile) = self.config.decks.remove(id)
                    && self.config.profiles.contains_key(&profile)
                {
                    self.config.active_profile = profile;
                }
                self.drop_missing_folders();
            }
            _ => {}
        }
    }

    /// Runs `f` with `id` selected, then selects the deck from before.
    pub fn on_deck<T>(&mut self, id: &str, f: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.config.deck.clone();
        self.select_deck(id);
        let out = f(self);
        if let Some(before) = before {
            self.select_deck(&before);
        }
        out
    }

    fn drop_missing_folders(&mut self) {
        let profile = self.config.profiles.get(&self.config.active_profile);
        self.view.folders.retain(|f| profile.is_some_and(|p| p.folders.contains_key(f)));
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Replaces the configuration, staying in the open folder if it still exists.
    pub fn set_config(&mut self, config: Config) {
        if let Some(id) = &config.deck {
            self.select_deck(id);
        }
        if config.active_profile != self.config.active_profile {
            self.view.folders.clear();
            self.view.home = None;
        }
        self.config = config;
        self.drop_missing_folders();
        // What was waiting belonged to the old bindings.
        self.view.waiting.clear();
        for view in self.parked.values_mut() {
            view.waiting.clear();
        }
    }

    /// Follows the program in front: its profile if one names it, otherwise the
    /// profile used before. Returns whether the profile changed.
    pub fn focus(&mut self, program: &str) -> bool {
        let claims = |p: &Profile| {
            p.deck.as_ref().is_none_or(|d| self.config.deck.as_ref() == Some(d))
                && p.apps.iter().any(|a| a.eq_ignore_ascii_case(program))
        };
        let wanted = self.config.profiles.iter().find(|(_, p)| claims(p)).map(|(id, _)| id);
        let active = &self.config.active_profile;
        let next = match wanted.cloned() {
            Some(id) if id == *active => return false,
            Some(id) => {
                self.view.home.get_or_insert_with(|| active.clone());
                id
            }
            None => match self.view.home.take() {
                Some(id) if self.config.profiles.contains_key(&id) => id,
                _ => return false,
            },
        };
        self.config.active_profile = next;
        self.view.folders.clear();
        true
    }

    /// The bindings that are currently on the deck.
    pub fn visible(&self) -> Option<&Controls> {
        let folder = self.view.folders.last().map_or(ROOT_FOLDER, String::as_str);
        self.config.profiles.get(&self.config.active_profile)?.folders.get(folder)
    }

    /// The visible controls that show their `on_image`: toggles by what was
    /// pressed, anything else by what `is_on` says about the system.
    pub fn lit(&self, mut is_on: impl FnMut(&Action) -> bool) -> Vec<Control> {
        let Some(controls) = self.visible() else { return Vec::new() };
        controls
            .iter()
            .filter(|(_, binding)| binding.on_image.is_some())
            .filter(|(control, binding)| match binding.action.as_ref().and_then(|a| a.resolve()) {
                Some(Action::Toggle { .. }) => self.toggled.contains(&self.button(**control)),
                Some(action) => is_on(&action),
                None => false,
            })
            .map(|(control, _)| *control)
            .collect()
    }

    /// The live tile on a control, if it has one.
    pub fn tile(&self, control: Control, now: Instant) -> Option<Tile> {
        match self.visible()?.get(&control)?.action.as_ref()?.resolve()? {
            Action::Clock { seconds, date, zone, no_occasions } => {
                Some(Tile::Clock { seconds, date, zone, no_occasions })
            }
            Action::Monitor { source, gauge, warn, alarm } => {
                Some(Tile::Monitor { source, gauge, warn, alarm })
            }
            action @ (Action::Command { .. }
            | Action::Status { .. }
            | Action::Value { .. }
            | Action::Weather { .. }) => Some(Tile::Feed(action)),
            Action::Counter { .. } => {
                let count = self.counts.get(&self.button(control));
                Some(Tile::Counter(count.copied().unwrap_or(0)))
            }
            Action::Timer { minutes, seconds, rest, .. } => {
                let passed = match self.timers.get(&self.button(control)) {
                    Some(Stopwatch::Running(since)) => now.saturating_duration_since(*since),
                    Some(Stopwatch::Stopped(time)) => *time,
                    None => Duration::ZERO,
                };
                let length = countdown(minutes, seconds);
                Some(if length.is_zero() {
                    Tile::Timer { time: passed, length, done: false, rest: false }
                } else if rest == 0 {
                    let time = length.saturating_sub(passed);
                    Tile::Timer { time, length, done: passed >= length, rest: false }
                } else {
                    let round = length + Duration::from_secs(u64::from(rest) * 60);
                    let into = Duration::from_nanos((passed.as_nanos() % round.as_nanos()) as u64);
                    let resting = into >= length;
                    let end = if resting { round } else { length };
                    let length = if resting { round - length } else { length };
                    Tile::Timer { time: end - into, length, done: false, rest: resting }
                })
            }
            _ => None,
        }
    }

    /// Names a button across profiles and folders.
    pub fn button(&self, control: Control) -> String {
        let folder = self.view.folders.last().map_or(ROOT_FOLDER, String::as_str);
        format!("{}/{folder}/{control}", self.config.active_profile)
    }

    fn dial_action(&self, knob: u8) -> Option<Action> {
        let controls = self.visible()?;
        [Control::KnobPress(knob), Control::KnobLeft(knob), Control::KnobRight(knob)]
            .into_iter()
            .find_map(|control| {
                let action = controls.get(&control)?.action.as_ref()?.resolve()?;
                matches!(action, Action::Dial { .. }).then_some(action)
            })
    }

    fn dial_key(&self, knob: u8) -> String {
        let folder = self.view.folders.last().map_or(ROOT_FOLDER, String::as_str);
        format!("{}/{folder}/dial:{knob}", self.config.active_profile)
    }

    /// A dial on this knob hides the strip zone above it.
    fn dial_covers(&self, knob: u8) -> bool {
        self.dial_action(knob)
            .is_some_and(|action| matches!(action, Action::Dial { modes, .. } if !modes.is_empty()))
    }

    /// The first left-to-right now-playing tile on the strip that takes swipes.
    fn swipe_media(&self, control: Control) -> Option<(Control, String, bool)> {
        // The way the finger goes along the track list: rightwards is forwards.
        let next = match control {
            Control::SwipeRight => true,
            Control::SwipeLeft => false,
            _ => return None,
        };
        let controls = self.visible()?;
        let mut zones: Vec<(u8, &crate::Binding)> = controls
            .iter()
            .filter_map(|(control, binding)| match control {
                Control::StripTap(i) => Some((*i, binding)),
                _ => None,
            })
            .collect();
        zones.sort_by_key(|(i, _)| *i);
        for (i, binding) in zones {
            if self.dial_covers(i) {
                continue;
            }
            let Some(Action::NowPlaying { source, swipe_track: true }) =
                binding.action.as_ref().and_then(|a| a.resolve())
            else {
                continue;
            };
            return Some((Control::StripTap(i), source, next));
        }
        None
    }

    /// The strip tile that will handle this swipe, if any, for error marking.
    pub fn swipe_track_control(&self, control: Control) -> Option<Control> {
        if self
            .visible()?
            .get(&control)
            .and_then(|binding| binding.action.as_ref())
            .and_then(|action| action.resolve())
            .is_some()
        {
            return None;
        }
        self.swipe_media(control).map(|(control, _, _)| control)
    }

    /// The dial on a knob, if one is assigned, with its open mode.
    pub fn dial(&self, knob: u8, now: Instant) -> Option<DialView> {
        let Some(Action::Dial { modes, .. }) = self.dial_action(knob) else { return None };
        if modes.is_empty() {
            return None;
        }
        let key = self.dial_key(knob);
        let index = self.dial_modes.get(&key).copied().unwrap_or(0) % modes.len();
        let mode = modes[index].clone();
        let timer =
            matches!(mode.function, DialFunction::Timer).then(|| self.dial_timer(&key, now));
        let night = self.config.is_night(self.hour);
        Some(DialView { mode, index, count: modes.len(), key, timer, night })
    }

    fn dial_timer(&self, key: &str, now: Instant) -> DialTimer {
        let Some(state) = self.dial_timers.get(key) else {
            let total = Duration::from_secs(5 * 60);
            return DialTimer { left: total, total, running: false, done: false };
        };
        let total = Duration::from_secs(u64::from(state.minutes) * 60);
        match state.started {
            Some(started) => {
                let left = state
                    .left
                    .unwrap_or(total)
                    .saturating_sub(now.saturating_duration_since(started));
                DialTimer { left, total, running: true, done: left.is_zero() }
            }
            None => {
                DialTimer { left: state.left.unwrap_or(total), total, running: false, done: false }
            }
        }
    }

    fn toggle_dial_timer(&mut self, key: &str, now: Instant) {
        let state = self.dial_timers.entry(key.to_string()).or_insert_with(DialTimerState::new);
        let total = Duration::from_secs(u64::from(state.minutes) * 60);
        match state.started {
            Some(started) => {
                let left = state
                    .left
                    .unwrap_or(total)
                    .saturating_sub(now.saturating_duration_since(started));
                state.started = None;
                // A finished countdown goes back to its preset.
                state.left = (!left.is_zero()).then_some(left);
            }
            None => {
                let left = state.left.unwrap_or(total);
                if left.is_zero() {
                    state.left = None;
                } else {
                    state.started = Some(now);
                }
            }
        }
    }

    fn dial_input(&mut self, control: Control, knob: u8, action: Action, now: Instant) -> Actions {
        let Action::Dial { modes, press } = action else { return Vec::new() };
        if modes.is_empty() {
            return Vec::new();
        }
        let key = self.dial_key(knob);
        let current = self.dial_modes.get(&key).copied().unwrap_or(0) % modes.len();
        let mode = &modes[current];
        match control {
            Control::KnobLeft(_) | Control::KnobRight(_) => {
                let direction: i32 = if matches!(control, Control::KnobLeft(_)) { -1 } else { 1 };
                let multiplier = if mode.accel {
                    match self.last_turn.get(&key).map(|last| now.saturating_duration_since(*last))
                    {
                        Some(gap) if gap <= Duration::from_millis(45) => 4,
                        Some(gap) if gap <= Duration::from_millis(120) => 2,
                        _ => 1,
                    }
                } else {
                    1
                };
                self.last_turn.insert(key.clone(), now);
                match &mode.function {
                    DialFunction::Timer => {
                        let state = self.dial_timers.entry(key).or_insert_with(DialTimerState::new);
                        if state.started.is_none() {
                            let minutes =
                                state.minutes as i32 + direction * multiplier * mode.step() as i32;
                            state.minutes = minutes.clamp(1, 180) as u32;
                            state.left = None;
                        }
                        Vec::new()
                    }
                    DialFunction::Brightness => {
                        let delta = direction * multiplier * mode.step() as i32;
                        self.nudge_brightness(delta);
                        Vec::new()
                    }
                    _ => vec![(
                        0,
                        Action::DialTurn {
                            dial: key,
                            mode: mode.clone(),
                            steps: direction * multiplier,
                        },
                    )],
                }
            }
            Control::KnobPress(_) => {
                if let Some(press) = press {
                    return self.run(control, Some(press));
                }
                if modes.len() > 1 {
                    self.dial_modes.insert(key, (current + 1) % modes.len());
                    return Vec::new();
                }
                match &mode.function {
                    DialFunction::Timer => self.toggle_dial_timer(&key, now),
                    DialFunction::Mixer => {
                        return vec![(0, Action::DialMixerNext { dial: key })];
                    }
                    _ => {}
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Handles a key going down or up. A key with a hold action runs on release,
    /// or from [`Engine::tick`] once it has been held long enough.
    pub fn input(&mut self, control: Control, pressed: bool, now: Instant) -> Actions {
        if let Control::KnobLeft(knob) | Control::KnobRight(knob) | Control::KnobPress(knob) =
            control
            && let Some(action) = self.dial_action(knob)
        {
            if !pressed {
                return Vec::new();
            }
            return self.dial_input(control, knob, action, now);
        }
        if pressed && let Some(Tile::Timer { done, .. }) = self.tile(control, now) {
            let button = self.button(control);
            match self.timers.remove(&button) {
                None => {
                    self.set_alarm(control, &button, now);
                    self.timers.insert(button, Stopwatch::Running(now));
                }
                Some(Stopwatch::Running(since)) => {
                    self.alarms.remove(&button);
                    if !done {
                        self.timers.insert(button, Stopwatch::Stopped(now - since));
                    }
                }
                Some(Stopwatch::Stopped(_)) => {}
            }
            return Vec::new();
        }
        if !pressed {
            return match self.view.held.iter().position(|h| h.control == control) {
                Some(i) => {
                    let held = self.view.held.remove(i);
                    self.pressed(held.control, held.press, now)
                }
                None => Vec::new(),
            };
        }
        // The second press of a pair replaces both.
        if let Some(i) = self.view.waiting.iter().position(|w| w.control == control) {
            let first = self.view.waiting.remove(i);
            let double = self.double_action(control);
            if now - first.since < DOUBLE_PRESS {
                return self.run(control, double);
            }
            let mut out = self.run(control, first.press);
            out.extend(self.input(control, true, now));
            return out;
        }
        let binding = self.visible().and_then(|c| c.get(&control));
        let mut press = binding.and_then(|b| b.action.clone());
        let mut hold = binding.and_then(|b| b.long_action.clone());
        match press.as_ref().and_then(|a| a.resolve()) {
            // Holding a counter resets it, unless the key does something else.
            Some(Action::Counter { .. }) if hold.is_none() => {
                hold = press.clone().map(|a| ActionRef { params: json!({ "reset": true }), ..a });
            }
            Some(_) => {}
            // A swipe with nothing assigned changes the track on an enabled
            // strip tile, or turns the pages when there is none.
            None => {
                if let Some((_, source, next)) = self.swipe_media(control) {
                    return vec![(0, Action::SkipTrack { source, next })];
                }
                let step = match control {
                    Control::SwipeLeft => Some(1),
                    Control::SwipeRight => Some(-1),
                    _ => None,
                };
                if let (Some(step), None, false) = (step, &press, self.config.fixed_pages) {
                    let params = json!({ "step": step });
                    press = Some(ActionRef { id: "page".into(), version: 1, params });
                }
            }
        }
        match hold {
            // Only keys report when they are released.
            Some(hold) if matches!(control, Control::Key(_)) => {
                self.view.held.push(Held { control, since: now, press, hold });
                Vec::new()
            }
            _ => self.pressed(control, press, now),
        }
    }

    fn double_action(&self, control: Control) -> Option<ActionRef> {
        self.visible()?.get(&control)?.double_action.clone()
    }

    /// Runs a finished press, or waits to see whether another one follows.
    fn pressed(&mut self, control: Control, press: Option<ActionRef>, now: Instant) -> Actions {
        if self.double_action(control).is_none() {
            return self.run(control, press);
        }
        self.view.waiting.push(Waiting { control, since: now, press });
        Vec::new()
    }

    fn set_alarm(&mut self, control: Control, button: &str, now: Instant) {
        let action = self.visible().and_then(|v| v.get(&control)?.action.as_ref()?.resolve());
        let Some(Action::Timer { minutes, seconds, rest, sound }) = action else { return };
        let length = countdown(minutes, seconds);
        if length.is_zero() || sound.is_empty() {
            return;
        }
        let rest = Duration::from_secs(u64::from(rest) * 60);
        let alarm = Alarm { due: now + length, sound, length, rest, resting: false };
        self.alarms.insert(button.to_string(), alarm);
    }

    /// Puts a page or folder on the deck, as chosen in the window.
    pub fn show(&mut self, folder: &str) {
        let profile = self.config.profiles.get(&self.config.active_profile);
        let known =
            folder != ROOT_FOLDER && profile.is_some_and(|p| p.folders.contains_key(folder));
        self.view = View { home: self.view.home.take(), ..View::default() };
        self.view.folders.extend(known.then(|| folder.to_string()));
    }

    /// Whether [`Engine::tick`] has anything to wait for.
    pub fn pending(&self) -> bool {
        !self.view.held.is_empty()
            || !self.view.waiting.is_empty()
            || self.alarms.values().any(|a| a.due <= Instant::now())
    }

    /// Runs the hold actions that are due, and single presses that stayed single.
    pub fn tick(&mut self, now: Instant) -> Actions {
        let mut out = Actions::new();
        while let Some(i) = self.view.waiting.iter().position(|w| now - w.since >= DOUBLE_PRESS) {
            let waiting = self.view.waiting.remove(i);
            out.extend(self.run(waiting.control, waiting.press));
        }
        while let Some(i) = self.view.held.iter().position(|h| now - h.since >= LONG_PRESS) {
            let held = self.view.held.remove(i);
            out.extend(self.run(held.control, Some(held.hold)));
        }
        self.alarms.retain(|_, alarm| {
            if alarm.due > now {
                return true;
            }
            let sound = Action::Sound { path: alarm.sound.clone(), device: String::new() };
            out.push((0, sound));
            // With a rest the two take turns until the timer is stopped.
            alarm.resting = !alarm.resting;
            alarm.due += if alarm.resting { alarm.rest } else { alarm.length };
            !alarm.rest.is_zero()
        });
        out
    }

    /// Navigation is applied here; everything else is returned in order, with
    /// sequences flattened, for the platform layer to execute.
    fn run(&mut self, control: Control, action: Option<ActionRef>) -> Actions {
        let mut out = Actions::new();
        let mut action = action.and_then(|a| a.resolve());
        if let Some(Action::Toggle { first, second }) = action {
            let button = self.button(control);
            let next = if self.toggled.remove(&button) {
                second
            } else {
                self.toggled.insert(button);
                first
            };
            action = next.resolve();
        }
        match action {
            // Counting needs to know which button it was.
            Some(Action::Counter { reset }) => {
                let count = self.counts.entry(self.button(control)).or_default();
                *count = if reset { 0 } else { count.saturating_add(1) };
            }
            Some(action) => self.apply(action, 0, &mut out),
            None => {}
        }
        out
    }

    /// Goes `step` pages on from the one that is open, past either end.
    fn turn(&mut self, step: i8) {
        let Some(profile) = self.config.profiles.get(&self.config.active_profile) else { return };
        let pages: Vec<&String> =
            profile.pages.iter().filter(|p| profile.folders.contains_key(*p)).collect();
        if pages.is_empty() {
            return;
        }
        // The first page is the root, so it is number 0.
        let open = self.view.folders.first();
        let here = open.and_then(|f| pages.iter().position(|p| *p == f)).map_or(0, |i| i + 1);
        let next = (here as isize + isize::from(step)).rem_euclid(pages.len() as isize + 1);
        let page = (next > 0).then(|| pages[next as usize - 1].clone());
        self.view.folders.clear();
        self.view.folders.extend(page);
    }

    // Recursion depth is bounded by the JSON parser's nesting limit.
    fn apply(&mut self, action: Action, delay: u64, out: &mut Actions) {
        match action {
            Action::SwitchProfile { profile } => {
                if self.config.profiles.contains_key(&profile) {
                    self.config.active_profile = profile;
                    self.view.folders.clear();
                    // Chosen by hand, so it stays.
                    self.view.home = None;
                }
            }
            Action::OpenFolder { folder } => {
                let profile = self.config.profiles.get(&self.config.active_profile);
                if profile.is_some_and(|p| p.folders.contains_key(&folder)) {
                    self.view.folders.push(folder);
                }
            }
            Action::Back => {
                self.view.folders.pop();
            }
            Action::Page { step } => self.turn(step),
            Action::Brightness { step } => self.nudge_brightness(step.into()),
            Action::Sequence { steps, delay_ms } => {
                for (i, step) in steps.iter().enumerate() {
                    if let Some(action) = step.resolve() {
                        self.apply(action, if i == 0 { delay } else { delay_ms }, out);
                    }
                }
            }
            Action::Wait { ms } => out.push((delay.saturating_add(ms), Action::Wait { ms })),
            other => out.push((delay, other)),
        }
    }
}
