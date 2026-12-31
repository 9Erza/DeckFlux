//! Plugins: folders with a `plugin.json` whose program is started for each
//! press and then exits, so an installed plugin costs nothing while unused.
//! The format is described in `docs/PLUGINS.md`.

use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::ExecuteError;

/// The version of the message a plugin receives.
const PROTOCOL: u32 = 1;
const LONGEST_RUN: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Field {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PluginAction {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Plugin {
    /// The folder's name.
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub protocol: u32,
    /// The program and its arguments, run inside the plugin's folder.
    pub command: Vec<String>,
    pub actions: Vec<PluginAction>,
}

fn load(folder: &Path) -> Option<Plugin> {
    let text = fs::read_to_string(folder.join("plugin.json")).ok()?;
    let mut plugin: Plugin = serde_json::from_str(&text).ok()?;
    plugin.id = folder.file_name()?.to_str()?.to_string();
    (plugin.protocol == PROTOCOL && !plugin.command.is_empty()).then_some(plugin)
}

/// The usable plugins in `folder`; broken or newer ones are left out.
pub fn plugins(folder: &Path) -> Vec<Plugin> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<Plugin> = entries.filter_map(|e| load(&e.path())).collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

pub fn run_plugin(
    folder: &Path,
    id: &str,
    action: &str,
    values: &BTreeMap<String, String>,
) -> Result<(), ExecuteError> {
    // The id comes from a profile, which may be someone else's: one folder name.
    let single = Path::new(id).file_name().is_some_and(|n| n == id);
    let home = folder.join(id);
    let plugin = single.then(|| load(&home)).flatten().ok_or("error.noPlugin")?;
    let own = home.join(&plugin.command[0]);
    let program = if own.is_file() { own } else { plugin.command[0].clone().into() };
    let mut command = Command::new(program);
    command
        .args(&plugin.command[1..])
        .current_dir(&home)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn()?;
    let message = json!({ "protocol": PROTOCOL, "action": action, "values": values });
    if let Some(mut input) = child.stdin.take() {
        // A plugin that does not read its input is not an error, nor may it
        // hold us up.
        thread::spawn(move || writeln!(input, "{message}"));
    }
    let id = id.to_string();
    let mut errors = child.stderr.take();
    // Read as it comes, or a talkative plugin would fill the pipe and hang.
    let (report, said) = mpsc::channel();
    thread::spawn(move || {
        let mut said = String::new();
        if let Some(pipe) = errors.as_mut() {
            let _ = pipe.take(4096).read_to_string(&mut said);
            let _ = report.send(said);
            let _ = std::io::copy(pipe, &mut std::io::sink());
        }
    });
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            if status.success() {
                return Ok(());
            }
            // A program the plugin left running keeps the pipe open.
            let said = said.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
            let line = said.lines().next().map_or(id.as_str(), str::trim_end);
            return Err(format!("error.pluginFailed|{line}").into());
        }
        if started.elapsed() > LONGEST_RUN {
            child.kill()?;
            child.wait()?;
            return Err(format!("error.pluginSlow|{id}").into());
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_a_plugin_and_reports_its_failure() {
        let folder = std::env::temp_dir().join(format!("deckflux-plugins-{}", std::process::id()));
        fs::create_dir_all(folder.join("fails")).unwrap();
        let command = if cfg!(windows) {
            json!(["cmd", "/c", "echo broken>&2 && exit 3"])
        } else {
            json!(["sh", "-c", "echo broken >&2; exit 3"])
        };
        let manifest = json!({ "name": "Fails", "protocol": 1, "command": command, "actions": [] });
        fs::write(folder.join("fails/plugin.json"), manifest.to_string()).unwrap();

        assert_eq!(plugins(&folder).len(), 1);
        let run = |id| run_plugin(&folder, id, "go", &BTreeMap::new()).unwrap_err().to_string();
        assert_eq!(run("fails"), "error.pluginFailed|broken");
        assert_eq!(run("../fails"), "error.noPlugin");
        assert_eq!(run("missing"), "error.noPlugin");
        fs::remove_dir_all(folder).unwrap();
    }
}
