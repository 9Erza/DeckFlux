use crate::{Action, Binding, Config, Control, Controls, ROOT_FOLDER};

/// Tracks the visible profile and folder and turns presses into actions.
pub struct Engine {
    config: Config,
    folders: Vec<String>,
}

impl Engine {
    pub fn new(config: Config) -> Self {
        Self { config, folders: Vec::new() }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Replaces the configuration, staying in the open folder if it still exists.
    pub fn set_config(&mut self, config: Config) {
        if config.active_profile != self.config.active_profile {
            self.folders.clear();
        }
        let profile = config.profiles.get(&config.active_profile);
        self.folders.retain(|f| profile.is_some_and(|p| p.folders.contains_key(f)));
        self.config = config;
    }

    /// The bindings that are currently on the deck.
    pub fn visible(&self) -> Option<&Controls> {
        let folder = self.folders.last().map_or(ROOT_FOLDER, String::as_str);
        self.config.profiles.get(&self.config.active_profile)?.folders.get(folder)
    }

    /// Handles a press. Navigation is applied here; everything else is returned
    /// in order, with sequences flattened, for the platform layer to execute.
    /// The `u64` is the delay in milliseconds before the action.
    pub fn press(&mut self, control: Control) -> Vec<(u64, Action)> {
        let action = self
            .visible()
            .and_then(|c| c.get(&control))
            .and_then(|b: &Binding| b.action.as_ref()?.resolve());
        let mut out = Vec::new();
        if let Some(action) = action {
            self.apply(action, 0, &mut out);
        }
        out
    }

    // Recursion depth is bounded by the JSON parser's nesting limit.
    fn apply(&mut self, action: Action, delay: u64, out: &mut Vec<(u64, Action)>) {
        match action {
            Action::SwitchProfile { profile } => {
                if self.config.profiles.contains_key(&profile) {
                    self.config.active_profile = profile;
                    self.folders.clear();
                }
            }
            Action::OpenFolder { folder } => {
                let profile = self.config.profiles.get(&self.config.active_profile);
                if profile.is_some_and(|p| p.folders.contains_key(&folder)) {
                    self.folders.push(folder);
                }
            }
            Action::Back => {
                self.folders.pop();
            }
            Action::Sequence { steps, delay_ms } => {
                for (i, step) in steps.iter().enumerate() {
                    if let Some(action) = step.resolve() {
                        self.apply(action, if i == 0 { delay } else { delay_ms }, out);
                    }
                }
            }
            other => out.push((delay, other)),
        }
    }
}
