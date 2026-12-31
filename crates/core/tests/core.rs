use std::fs;

use deckflux_core::{
    Action, ActionRef, Binding, Config, ConfigError, Control, Engine, ROOT_FOLDER,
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
    assert!(engine.press(Control::Key(0)).is_empty());
    let text = |t: &str| Action::Text { text: t.into() };
    assert_eq!(engine.press(Control::Key(0)), [(0, text("a")), (50, text("b"))]);
    // The sequence went back to the root folder.
    assert!(engine.visible().unwrap().contains_key(&Control::Key(0)));
    assert!(engine.press(Control::Key(1)).is_empty());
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
