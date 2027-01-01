use std::{
    fs,
    time::{Duration, Instant},
};

use deckflux_core::{
    Action, ActionRef, Actions, Binding, Config, ConfigError, Control, DialFunction, Engine, Media,
    Night, ROOT_FOLDER, Tile,
};
use serde_json::json;

fn action(id: &str, params: serde_json::Value) -> ActionRef {
    ActionRef { id: id.into(), version: 1, params }
}

fn bind(config: &mut Config, folder: &str, control: Control, action: ActionRef) {
    let profile = config.profiles.get_mut("default").unwrap();
    let binding = Binding { action: Some(action), ..Default::default() };
    profile.folders.entry(folder.into()).or_default().insert(control, binding);
}

fn press(engine: &mut Engine, control: Control) -> Actions {
    engine.input(control, true, Instant::now())
}

#[test]
fn a_held_key_runs_its_second_action_instead() {
    let text = |t: &str| action("text", json!({ "text": t }));
    let mut config = Config::default();
    bind(&mut config, ROOT_FOLDER, Control::Key(0), text("short"));
    let profile = config.profiles.get_mut("default").unwrap();
    let controls = profile.folders.get_mut(ROOT_FOLDER).unwrap();
    controls.get_mut(&Control::Key(0)).unwrap().long_action = Some(text("long"));

    let mut engine = Engine::new(config);
    let t = Instant::now();
    let later = t + Duration::from_millis(600);
    let ran = |t: &str| [(0, Action::Text { text: t.into() })];

    assert!(engine.input(Control::Key(0), true, t).is_empty());
    assert!(engine.tick(t).is_empty());
    assert_eq!(engine.input(Control::Key(0), false, t), ran("short"));

    assert!(engine.input(Control::Key(0), true, t).is_empty());
    assert_eq!(engine.tick(later), ran("long"));
    assert!(engine.tick(later).is_empty());
    assert!(engine.input(Control::Key(0), false, later).is_empty());
}

#[test]
fn a_new_installation_links_to_the_author_and_brightness_stays_visible() {
    let mut config = Config::default();
    let support = &config.profiles["default"].folders[ROOT_FOLDER][&Control::Key(0)];
    assert!(support.action.as_ref().unwrap().resolve().is_some());

    bind(
        &mut config,
        ROOT_FOLDER,
        Control::KnobLeft(1),
        action("brightness", json!({"step": -100})),
    );
    let mut engine = Engine::new(config);
    assert!(press(&mut engine, Control::KnobLeft(1)).is_empty());
    assert_eq!(engine.config().brightness, 5);
}

#[test]
fn at_night_a_brightness_key_changes_the_night_level() {
    let mut config = Config {
        night: Some(deckflux_core::Night { from: 22, to: 7, brightness: 20 }),
        ..Config::default()
    };
    let up = action("brightness", json!({"step": 10}));
    bind(&mut config, ROOT_FOLDER, Control::KnobLeft(1), up);
    let day = config.brightness;
    let mut engine = Engine::new(config);
    engine.set_hour(23);
    press(&mut engine, Control::KnobLeft(1));
    assert_eq!(engine.config().brightness_at(23), 30);
    assert_eq!(engine.config().brightness, day);
}

#[test]
fn a_toggle_alternates_between_its_actions() {
    let text = |t: &str| action("text", json!({ "text": t }));
    let mut config = Config::default();
    let toggle = action("toggle", json!({ "first": text("a"), "second": text("b") }));
    bind(&mut config, ROOT_FOLDER, Control::Key(0), toggle);
    let mut engine = Engine::new(config);
    let ran = |t: &str| [(0, Action::Text { text: t.into() })];
    for expected in ["a", "b", "a"] {
        assert_eq!(press(&mut engine, Control::Key(0)), ran(expected));
    }
}

#[test]
fn folders_and_sequences() {
    let mut config = Config::default();
    let folder = action("open_folder", json!({ "folder": "media" }));
    bind(&mut config, ROOT_FOLDER, Control::Key(0), folder);
    let steps = json!([
        action("text", json!({ "text": "a" })),
        action("back", serde_json::Value::Null),
        action("text", json!({ "text": "b" })),
    ]);
    let sequence = action("sequence", json!({ "steps": steps, "delay_ms": 50 }));
    bind(&mut config, "media", Control::Key(0), sequence);

    let mut engine = Engine::new(config);
    assert!(press(&mut engine, Control::Key(0)).is_empty());
    let text = |t: &str| Action::Text { text: t.into() };
    assert_eq!(press(&mut engine, Control::Key(0)), [(0, text("a")), (50, text("b"))]);
    // The sequence went back to the root folder.
    assert!(engine.visible().unwrap().contains_key(&Control::Key(0)));
    assert!(press(&mut engine, Control::Key(1)).is_empty());
}

#[test]
fn config_round_trip_keeps_unknown_actions_and_refuses_newer_files() {
    let path = std::env::temp_dir().join(format!("deckflux-test-{}.json", std::process::id()));
    let mut config = Config::default();
    let plugin = action("plugin.example", json!({ "x": 1 }));
    assert!(plugin.resolve().is_none());
    bind(&mut config, ROOT_FOLDER, Control::KnobLeft(2), plugin);
    config.save(&path).unwrap();
    config.save(&path).unwrap(); // Replacing an existing file works too.
    assert_eq!(Config::load(&path).unwrap(), config);

    fs::write(&path, r#"{"version":2}"#).unwrap();
    assert!(matches!(Config::load(&path), Err(ConfigError::NewerVersion(2))));
    fs::write(&path, "{").unwrap();
    assert!(matches!(Config::load(&path), Err(ConfigError::Parse(_))));
    fs::remove_file(&path).unwrap();
    assert_eq!(Config::load(&path).unwrap(), Config::default());
}

#[test]
fn a_file_from_the_first_alpha_still_loads_and_stays_as_it_was() {
    // Written before profiles could name a deck and clocks a time zone.
    let old = r#"{"version":1,"brightness":60,"active_profile":"default","profiles":{"default":{
        "name":"Default","apps":["obs64.exe"],"folders":{"root":{"key:0":{"action":
        {"id":"clock","version":1,"params":{"seconds":true}}}}}}}}"#;
    let path = std::env::temp_dir().join(format!("deckflux-old-{}.json", std::process::id()));
    fs::write(&path, old).unwrap();
    let config = Config::load(&path).unwrap();
    config.save(&path).unwrap();
    let saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    fs::remove_file(&path).unwrap();
    let profile = &saved["profiles"]["default"];
    assert!(profile.get("deck").is_none());
    assert_eq!(profile["apps"][0], "obs64.exe");
    assert_eq!(profile["folders"]["root"]["key:0"]["action"]["params"], json!({"seconds": true}));
}

#[test]
fn lights_toggles_by_presses_and_other_actions_by_the_system() {
    let step = |id: &str| json!({ "id": "media", "version": 1, "params": { "command": id } });
    let binding = |action: serde_json::Value| Binding {
        on_image: Some("on".into()),
        action: Some(serde_json::from_value(action).unwrap()),
        ..Binding::default()
    };
    let mut config = Config::default();
    let root = config.profiles.get_mut("default").unwrap().folders.get_mut(ROOT_FOLDER).unwrap();
    let toggle = json!({ "first": step("next"), "second": step("previous") });
    root.insert(
        Control::Key(0),
        binding(json!({ "id": "toggle", "version": 1, "params": toggle })),
    );
    root.insert(Control::Key(1), binding(step("mute")));
    let mut engine = Engine::new(config);

    assert_eq!(engine.lit(|_| false), []);
    engine.input(Control::Key(0), true, Instant::now());
    assert_eq!(engine.lit(|_| true), [Control::Key(0), Control::Key(1)]);
    engine.input(Control::Key(0), true, Instant::now());
    assert_eq!(engine.lit(|_| false), []);
}

#[test]
fn a_program_brings_up_its_profile_and_leaving_it_goes_back() {
    let mut config = Config::default();
    let mut game = config.profiles["default"].clone();
    game.apps = vec!["game.exe".into()];
    config.profiles.insert("game".into(), game);
    let mut engine = Engine::new(config);

    assert!(!engine.focus("notepad.exe"));
    assert!(engine.focus("Game.exe"));
    assert!(!engine.focus("game.exe"));
    assert_eq!(engine.config().active_profile, "game");
    assert!(engine.focus("notepad.exe"));
    assert_eq!(engine.config().active_profile, "default");
}

#[test]
fn a_profile_can_follow_programs_on_one_deck_only() {
    let mut config = Config::default();
    let mut game = config.profiles["default"].clone();
    game.apps = vec!["game.exe".into()];
    game.deck = Some("big".into());
    config.profiles.insert("game".into(), game);
    let mut engine = Engine::new(config);

    engine.select_deck("small");
    assert!(!engine.focus("game.exe"));
    engine.select_deck("big");
    assert!(engine.focus("game.exe"));
}

#[test]
fn a_countdown_with_a_sound_rings_once_unless_stopped_first() {
    let mut config = Config::default();
    let root = config.profiles.get_mut("default").unwrap().folders.get_mut(ROOT_FOLDER).unwrap();
    let params = json!({ "minutes": 1, "sound": "bell.wav" });
    let action = Some(action("timer", params));
    root.insert(Control::Key(0), Binding { action, ..Binding::default() });
    let mut engine = Engine::new(config);
    let start = Instant::now();
    let later = |s| start + Duration::from_secs(s);

    engine.input(Control::Key(0), true, start);
    assert!(engine.tick(later(59)).is_empty());
    assert_eq!(engine.tick(later(60)).len(), 1);
    assert!(engine.tick(later(600)).is_empty());

    // Stopped, reset and started again, then stopped before the end.
    for at in [601, 602, 603, 610] {
        engine.input(Control::Key(0), true, later(at));
    }
    assert!(engine.tick(later(900)).is_empty());
}

#[test]
fn the_window_can_put_a_page_on_the_deck_and_back_leaves_it() {
    let mut config = Config::default();
    config
        .profiles
        .get_mut("default")
        .unwrap()
        .folders
        .insert("Monitor".into(), Default::default());
    bind(&mut config, "Monitor", Control::Key(0), action("back", json!(null)));
    bind(&mut config, ROOT_FOLDER, Control::Key(1), action("media", json!({ "command": "mute" })));
    let root = config.profiles["default"].folders[ROOT_FOLDER].clone();
    let mut engine = Engine::new(config);
    engine.show("Monitor");
    assert_eq!(engine.visible().unwrap().len(), 1);
    press(&mut engine, Control::Key(0));
    assert_eq!(engine.visible(), Some(&root));
    engine.show("Nothing");
    assert_eq!(engine.visible(), Some(&root));
}

#[test]
fn a_timer_counts_seconds_too() {
    let mut config = Config::default();
    bind(&mut config, ROOT_FOLDER, Control::Key(0), action("timer", json!({ "seconds": 30 })));
    let engine = Engine::new(config);
    let tile = engine.tile(Control::Key(0), Instant::now());
    assert!(matches!(tile, Some(Tile::Timer { time, .. }) if time.as_secs() == 30));
}

#[test]
fn a_timer_key_starts_stops_and_resets_a_countdown() {
    let mut config = Config::default();
    let root = config.profiles.get_mut("default").unwrap().folders.get_mut(ROOT_FOLDER).unwrap();
    let timer = json!({ "id": "timer", "version": 1, "params": { "minutes": 1 } });
    let action = Some(serde_json::from_value(timer).unwrap());
    root.insert(Control::Key(0), Binding { action, ..Binding::default() });
    let mut engine = Engine::new(config);

    let start = Instant::now();
    let later = |s| start + Duration::from_secs(s);
    let left = |engine: &Engine, at| match engine.tile(Control::Key(0), at) {
        Some(Tile::Timer { time, done, .. }) => (time.as_secs(), done),
        other => panic!("{other:?}"),
    };
    assert_eq!(left(&engine, start), (60, false));
    engine.input(Control::Key(0), true, start);
    assert_eq!(left(&engine, later(70)), (0, true));
    engine.input(Control::Key(0), true, later(20));
    assert_eq!(left(&engine, later(50)), (40, false));
    engine.input(Control::Key(0), true, later(50));
    assert_eq!(left(&engine, later(90)), (60, false));
}

#[test]
fn a_finished_countdown_resets_on_first_press() {
    let mut config = Config::default();
    bind(&mut config, ROOT_FOLDER, Control::Key(0), action("timer", json!({ "minutes": 1 })));
    let mut engine = Engine::new(config);
    let start = Instant::now();
    let later = |s| start + Duration::from_secs(s);
    let left = |engine: &Engine, at| match engine.tile(Control::Key(0), at) {
        Some(Tile::Timer { time, done, .. }) => (time.as_secs(), done),
        other => panic!("{other:?}"),
    };

    engine.input(Control::Key(0), true, start);
    assert_eq!(left(&engine, later(70)), (0, true));
    // One press resets a finished countdown back to its preset.
    engine.input(Control::Key(0), true, later(70));
    assert_eq!(left(&engine, later(75)), (60, false));
    // Next press starts it again.
    engine.input(Control::Key(0), true, later(75));
    assert_eq!(left(&engine, later(85)), (50, false));
}

#[test]
fn swipes_turn_pages_and_a_held_counter_starts_over() {
    let mut config = Config::default();
    let profile = config.profiles.get_mut("default").unwrap();
    let counter = json!({ "id": "counter", "version": 1, "params": {} });
    let action = Some(serde_json::from_value(counter).unwrap());
    let key = (Control::Key(0), Binding { action, ..Binding::default() });
    profile.folders.insert("two".into(), [key.clone()].into());
    profile.pages = vec!["two".into()];
    let mut engine = Engine::new(config);
    let now = Instant::now();

    engine.input(Control::SwipeRight, true, now);
    assert!(engine.visible().unwrap().contains_key(&Control::Key(0)));
    for _ in 0..2 {
        engine.input(Control::Key(0), true, now);
        engine.input(Control::Key(0), false, now);
    }
    assert_eq!(engine.tile(Control::Key(0), now), Some(Tile::Counter(2)));
    engine.input(Control::Key(0), true, now);
    engine.tick(now + Duration::from_secs(1));
    assert_eq!(engine.tile(Control::Key(0), now), Some(Tile::Counter(0)));
    engine.input(Control::SwipeLeft, true, now);
    assert_eq!(engine.tile(Control::Key(0), now), None);
}

#[test]
fn swipe_on_a_track_tile_reports_its_button_for_failure_marks() {
    let mut config = Config::default();
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::StripTap(2),
        action("now_playing", json!({ "source": "spotify.exe", "swipe_track": true })),
    );
    let engine = Engine::new(config.clone());
    assert_eq!(engine.swipe_track_control(Control::SwipeLeft), Some(Control::StripTap(2)));
    assert_eq!(engine.swipe_track_control(Control::SwipeRight), Some(Control::StripTap(2)));

    // An explicit swipe action wins, so there is no tile to mark as failed.
    bind(&mut config, ROOT_FOLDER, Control::SwipeLeft, action("page", json!({ "step": 1 })));
    let engine = Engine::new(config);
    assert_eq!(engine.swipe_track_control(Control::SwipeLeft), None);
}

#[cfg(unix)]
#[test]
fn config_file_is_private_to_the_user() {
    use std::os::unix::fs::PermissionsExt;
    let folder = std::env::temp_dir().join(format!("deckflux-perms-{}", std::process::id()));
    let path = folder.join("config.json");
    Config::default().save(&path).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn keeps_one_backup_a_day_and_only_the_newest() {
    let folder = std::env::temp_dir().join(format!("deckflux-backup-{}", std::process::id()));
    let path = folder.join("config.json");
    let config = Config {
        obs: Some(deckflux_core::ObsServer { password: "example".into(), ..Default::default() }),
        ..Default::default()
    };
    config.save(&path).unwrap();
    for day in ["2027-01-01", "2027-01-01", "2027-01-02", "2027-01-03"] {
        Config::back_up(&path, day, 2).unwrap();
    }
    let copy = Config::load(&folder.join("backups/config-2027-01-03.json")).unwrap();
    assert!(copy.obs.unwrap().password.is_empty());
    assert_eq!(Config::load(&path).unwrap(), config);
    let mut kept: Vec<_> = fs::read_dir(folder.join("backups"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    kept.sort();
    assert_eq!(kept, ["config-2027-01-02.json", "config-2027-01-03.json"]);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn tells_one_press_from_two() {
    let media = |command: &str| {
        let value = json!({ "id": "media", "version": 1, "params": { "command": command } });
        Some(serde_json::from_value::<ActionRef>(value).unwrap())
    };
    let mut config = Config::default();
    let root = config.profiles.get_mut("default").unwrap().folders.get_mut(ROOT_FOLDER).unwrap();
    let binding =
        Binding { action: media("next"), double_action: media("previous"), ..Binding::default() };
    root.insert(Control::Key(0), binding);
    let mut engine = Engine::new(config);
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let commands = |actions: Actions| -> Vec<Action> { actions.into_iter().map(|a| a.1).collect() };

    assert!(engine.input(Control::Key(0), true, at(0)).is_empty());
    let double = commands(engine.input(Control::Key(0), true, at(100)));
    assert_eq!(double, [Action::Media { command: Media::Previous }]);
    assert!(engine.input(Control::Key(0), true, at(1000)).is_empty());
    assert!(engine.pending());
    assert!(engine.tick(at(1200)).is_empty());
    let single = commands(engine.tick(at(1300)));
    assert_eq!(single, [Action::Media { command: Media::Next }]);
    assert!(!engine.pending());
}

#[test]
fn each_deck_keeps_its_own_profile() {
    let mut config = Config::default();
    let work = config.profiles["default"].clone();
    config.profiles.insert("work".into(), work);
    let mut engine = Engine::new(config);

    engine.select_deck("one");
    engine.select_deck("two");
    assert_eq!(engine.config().active_profile, "default");
    let mut config = engine.config().clone();
    config.active_profile = "work".into();
    engine.set_config(config);

    assert_eq!(engine.on_deck("one", |e| e.config().active_profile.clone()), "default");
    // Looking at another deck changes nothing.
    assert_eq!(engine.config().deck.as_deref(), Some("two"));
    assert_eq!(engine.config().active_profile, "work");
    engine.select_deck("one");
    assert_eq!(engine.config().active_profile, "default");
    assert_eq!(engine.config().decks["two"], "work");
}

#[test]
fn a_countdown_with_a_rest_takes_turns() {
    let mut config = Config::default();
    let timer = action("timer", json!({ "minutes": 2, "rest": 1 }));
    let binding = Binding { action: Some(timer), ..Binding::default() };
    config
        .profiles
        .get_mut("default")
        .unwrap()
        .folders
        .get_mut(ROOT_FOLDER)
        .unwrap()
        .insert(Control::Key(0), binding);
    let mut engine = Engine::new(config);
    let start = Instant::now();
    engine.input(Control::Key(0), true, start);
    let at = |seconds| match engine.tile(Control::Key(0), start + Duration::from_secs(seconds)) {
        Some(Tile::Timer { time, rest, .. }) => (time.as_secs(), rest),
        other => panic!("{other:?}"),
    };
    assert_eq!(at(30), (90, false));
    assert_eq!(at(150), (30, true));
    assert_eq!(at(200), (100, false));
}

#[test]
fn the_night_dims_the_deck_also_over_midnight() {
    let night =
        |from, to| Config { night: Some(Night { from, to, brightness: 10 }), ..Config::default() };
    let over = night(22, 7);
    assert_eq!([21, 22, 3, 7].map(|h| over.brightness_at(h)), [60, 10, 10, 60]);
    let within = night(1, 5);
    assert_eq!([0, 1, 5].map(|h| within.brightness_at(h)), [60, 10, 60]);
    assert_eq!(night(3, 3).brightness_at(3), 60);
}

#[test]
fn an_old_now_playing_button_still_resolves_and_follows_the_default_player() {
    let old = action("now_playing", serde_json::Value::Null);
    assert_eq!(
        old.resolve(),
        Some(Action::NowPlaying { source: String::new(), swipe_track: false })
    );
    let chosen = action("now_playing", json!({ "source": "spotify.exe" }));
    assert_eq!(
        chosen.resolve(),
        Some(Action::NowPlaying { source: "spotify.exe".into(), swipe_track: false })
    );
    let swiping = action("now_playing", json!({ "source": "spotify.exe", "swipe_track": true }));
    assert_eq!(
        swiping.resolve(),
        Some(Action::NowPlaying { source: "spotify.exe".into(), swipe_track: true })
    );
}

#[test]
fn a_swipe_prefers_its_own_action_before_a_track_tile() {
    let mut config = Config::default();
    bind(&mut config, ROOT_FOLDER, Control::SwipeLeft, action("text", json!({ "text": "own" })));
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::StripTap(1),
        action("now_playing", json!({ "source": "spotify.exe", "swipe_track": true })),
    );
    let mut engine = Engine::new(config);

    assert_eq!(press(&mut engine, Control::SwipeLeft), [(0, Action::Text { text: "own".into() })]);
    assert!(engine.visible().unwrap().contains_key(&Control::StripTap(1)));
}

#[test]
fn a_swipe_on_an_enabled_now_playing_tile_skips_its_source() {
    let mut config = Config::default();
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::StripTap(2),
        action("now_playing", json!({ "source": "spotify.exe", "swipe_track": true })),
    );
    let profile = config.profiles.get_mut("default").unwrap();
    profile.folders.insert("two".into(), Default::default());
    profile.pages = vec!["two".into()];
    let mut engine = Engine::new(config);

    assert_eq!(
        press(&mut engine, Control::SwipeRight),
        [(0, Action::SkipTrack { source: "spotify.exe".into(), next: true })]
    );
    assert_eq!(
        press(&mut engine, Control::SwipeLeft),
        [(0, Action::SkipTrack { source: "spotify.exe".into(), next: false })]
    );
    assert!(engine.visible().unwrap().contains_key(&Control::StripTap(2)));
}

#[test]
fn the_leftmost_visible_enabled_tile_wins_a_swipe() {
    let mut config = Config::default();
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::StripTap(0),
        action("now_playing", json!({ "source": "disabled.exe" })),
    );
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::StripTap(3),
        action("now_playing", json!({ "source": "right.exe", "swipe_track": true })),
    );
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::StripTap(1),
        action("now_playing", json!({ "source": "left.exe", "swipe_track": true })),
    );
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::Key(0),
        action("now_playing", json!({ "source": "key.exe", "swipe_track": true })),
    );
    let profile = config.profiles.get_mut("default").unwrap();
    profile.folders.insert("two".into(), Default::default());
    profile.pages = vec!["two".into()];
    let mut engine = Engine::new(config);

    assert_eq!(
        press(&mut engine, Control::SwipeRight),
        [(0, Action::SkipTrack { source: "left.exe".into(), next: true })]
    );
    assert!(engine.visible().unwrap().contains_key(&Control::StripTap(1)));
}

#[test]
fn a_dial_on_the_strip_hides_its_tile_from_swipes() {
    let mut config = Config::default();
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::KnobPress(1),
        action("dial", json!({ "modes": [ { "function": "volume" } ] })),
    );
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::StripTap(1),
        action("now_playing", json!({ "source": "covered.exe", "swipe_track": true })),
    );
    let profile = config.profiles.get_mut("default").unwrap();
    profile.folders.insert("two".into(), Default::default());
    profile.pages = vec!["two".into()];
    let mut engine = Engine::new(config);

    // The covered tile does not count, so the swipe turns the page instead.
    assert!(press(&mut engine, Control::SwipeLeft).is_empty());
    assert!(!engine.visible().unwrap().contains_key(&Control::StripTap(1)));
    assert!(engine.visible().unwrap().is_empty());
    assert_eq!(engine.swipe_track_control(Control::SwipeLeft), None);
}

#[test]
fn an_old_tile_without_swipe_track_or_with_it_off_turns_pages() {
    let mut config = Config::default();
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::StripTap(1),
        action("now_playing", json!({ "source": "spotify.exe" })),
    );
    let profile = config.profiles.get_mut("default").unwrap();
    profile.folders.insert("two".into(), Default::default());
    profile.pages = vec!["two".into()];
    let mut engine = Engine::new(config);

    assert!(press(&mut engine, Control::SwipeLeft).is_empty());
    assert!(engine.visible().unwrap().is_empty());
}

#[test]
fn an_old_media_dial_still_follows_windows_and_can_choose_a_source() {
    let old =
        action("dial", json!({ "modes": [ { "function": "seek" }, { "function": "track" } ] }));
    assert_eq!(
        old.resolve(),
        Some(Action::Dial {
            modes: vec![
                deckflux_core::DialMode {
                    function: DialFunction::Seek { source: String::new() },
                    step: 0,
                    accel: true,
                },
                deckflux_core::DialMode {
                    function: DialFunction::Track { source: String::new() },
                    step: 0,
                    accel: true,
                },
            ],
            press: None,
        })
    );
    let chosen =
        action("dial", json!({ "modes": [ { "function": "seek", "source": "spotify.exe" } ] }));
    let Some(Action::Dial { modes, .. }) = chosen.resolve() else { panic!("dial did not resolve") };
    assert_eq!(modes[0].function, DialFunction::Seek { source: "spotify.exe".into() });
}

#[test]
fn a_dial_turns_its_mode_and_press_steps_to_the_next() {
    let mut config = Config::default();
    let dial = action(
        "dial",
        json!({ "modes": [
            { "function": "volume", "step": 2 },
            { "function": "mic_gain" }
        ] }),
    );
    bind(&mut config, ROOT_FOLDER, Control::KnobLeft(0), dial);
    let mut engine = Engine::new(config);
    let now = Instant::now();

    let first = engine.input(Control::KnobRight(0), true, now);
    assert_eq!(first.len(), 1);
    match &first[0].1 {
        Action::DialTurn { steps, mode, dial, .. } => {
            assert_eq!(*steps, 1);
            assert_eq!(mode.function, DialFunction::Volume);
            assert!(dial.ends_with("/dial:0"), "{dial}");
        }
        other => panic!("{other:?}"),
    }
    // A fast second turn moves four steps.
    let fast = engine.input(Control::KnobRight(0), true, now + Duration::from_millis(30));
    assert!(matches!(&fast[0].1, Action::DialTurn { steps: 4, .. }));
    // The knob reports a release after the turn; it does nothing.
    assert!(engine.input(Control::KnobRight(0), false, now).is_empty());

    // Pressing without a press action steps to the next mode.
    assert!(engine.input(Control::KnobPress(0), true, now).is_empty());
    let view = engine.dial(0, now).unwrap();
    assert_eq!((view.index, view.count), (1, 2));
    assert_eq!(view.mode.function, DialFunction::MicGain);
    let left = engine.input(Control::KnobLeft(0), true, now + Duration::from_secs(1));
    assert!(matches!(&left[0].1, Action::DialTurn { steps: -1, .. }));
}

#[test]
fn a_dial_can_run_its_press_action_or_defaults_for_the_mixer_and_timer() {
    let mut config = Config::default();
    let press = action("microphone", json!({ "command": "toggle" }));
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::KnobPress(0),
        action("dial", json!({ "modes": [{ "function": "volume" }], "press": press })),
    );
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::KnobLeft(1),
        action("dial", json!({ "modes": [{ "function": "mixer" }] })),
    );
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::KnobPress(2),
        action("dial", json!({ "modes": [{ "function": "brightness", "step": 10 }] })),
    );
    bind(
        &mut config,
        ROOT_FOLDER,
        Control::KnobPress(3),
        action("dial", json!({ "modes": [{ "function": "timer", "step": 2 }] })),
    );
    let mut engine = Engine::new(config);
    let now = Instant::now();

    let pressed = engine.input(Control::KnobPress(0), true, now);
    assert_eq!(pressed[0].1, Action::Microphone { command: deckflux_core::Microphone::Toggle });

    let mixer = engine.input(Control::KnobPress(1), true, now);
    assert!(matches!(&mixer[0].1, Action::DialMixerNext { dial } if dial.ends_with("/dial:1")));

    let before = engine.config().brightness;
    assert!(engine.input(Control::KnobRight(2), true, now).is_empty());
    let after = engine.config().brightness;
    assert!(after > before);

    // The timer dial starts at five minutes, turns in minutes and starts on press.
    let timer = |engine: &Engine, at| engine.dial(3, at).unwrap().timer.unwrap();
    assert_eq!(timer(&engine, now).left, Duration::from_secs(300));
    assert!(engine.input(Control::KnobLeft(3), true, now).is_empty());
    assert_eq!(timer(&engine, now).left, Duration::from_secs(180));
    assert!(engine.input(Control::KnobPress(3), true, now).is_empty());
    let later = now + Duration::from_secs(30);
    let running = timer(&engine, later);
    assert!(running.running && !running.done);
    assert_eq!(running.left, Duration::from_secs(150));
    // Pressing again pauses it, keeping the time left.
    assert!(engine.input(Control::KnobPress(3), true, later).is_empty());
    let paused = timer(&engine, later + Duration::from_secs(10));
    assert!(!paused.running);
    assert_eq!(paused.left, Duration::from_secs(150));
    // Turning while paused changes the preset again.
    assert!(engine.input(Control::KnobRight(3), true, now + Duration::from_secs(60)).is_empty());
    assert_eq!(timer(&engine, now).left, Duration::from_secs(300));
}
