//! The small command-line side started by AI tool hooks and status lines,
//! before the application window (or a second instance) is set up.

use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

use serde_json::{Value, json};

/// Runs `deckflux --agent <port> <token> <kind> <tool>` and returns the exit code.
pub fn run(args: &[String]) -> i32 {
    let Some(port) = args.first().and_then(|value| value.parse::<u16>().ok()) else {
        return 0;
    };
    let Some(token) = args.get(1) else { return 0 };
    let kind = args.get(2).map(String::as_str).unwrap_or("");
    let tool = args.get(3).map(String::as_str).unwrap_or("");
    match kind {
        "hook" => {
            let stdin = read_stdin();
            // Antigravity expects an answer in JSON; an empty one decides nothing.
            if tool == "antigravity" {
                let _ = writeln!(std::io::stdout(), "{{}}");
            }
            if std::env::var_os(crate::usage::POLL_ENV).is_some() {
                return 0;
            }
            if let Some(phase) = hook_phase(&stdin) {
                let body = if phase == "clear" {
                    json!({ "tool": tool, "clear": true })
                } else {
                    json!({ "tool": tool, "phase": phase })
                };
                let _ = post(port, token, &body);
            }
        }
        "statusline" => {
            let stdin = read_stdin();
            let (line, limits) = statusline(&stdin, tool);
            let _ = writeln!(std::io::stdout(), "{line}");
            let _ = std::io::stdout().flush();
            if std::env::var_os(crate::usage::POLL_ENV).is_none() && !limits.is_empty() {
                let body = json!({ "tool": tool, "limits": limits });
                let _ = post(port, token, &body);
            }
        }
        _ => {}
    }
    0
}

fn read_stdin() -> String {
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    text
}

/// What a Claude Code hook event says the agent is doing now.
fn hook_phase(stdin: &str) -> Option<&'static str> {
    let value: Value = serde_json::from_str(stdin).ok()?;
    let event = value["hook_event_name"].as_str().or_else(|| value["hookEventName"].as_str())?;
    match event {
        "SessionStart" => Some("idle"),
        // Antigravity, before each call to the model.
        "PreInvocation" => Some("working"),
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" | "PostToolUseFailure" => Some("working"),
        "PermissionRequest" => Some("waiting"),
        "Stop" => Some("done"),
        "SessionEnd" => Some("clear"),
        "Notification" => match value["notification_type"].as_str() {
            Some("permission_prompt") => Some("waiting"),
            Some("idle_prompt") => Some("done"),
            _ => None,
        },
        _ => None,
    }
}

fn tool_title(tool: &str) -> &'static str {
    match tool {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        "claude_app" => "Claude",
        "chatgpt" => "ChatGPT",
        _ => "AI",
    }
}

/// The text the status line prints, and the limits to send home.
fn statusline(stdin: &str, tool: &str) -> (String, Vec<Value>) {
    let value: Value = serde_json::from_str(stdin).unwrap_or(Value::Null);
    let model = value["model"]["display_name"]
        .as_str()
        .or_else(|| value["model"].as_str())
        .unwrap_or(tool_title(tool));
    let mut limits = Vec::new();
    let mut parts = Vec::new();
    if let Some(map) = value["rate_limits"].as_object() {
        let mut keys: Vec<&String> = map.keys().collect();
        keys.sort_by_key(|key| match key.as_str() {
            "five_hour" => 0,
            "seven_day" => 1,
            _ => 2,
        });
        for key in keys {
            let label = match key.as_str() {
                "five_hour" => "5h",
                "seven_day" => "7d",
                other => other,
            };
            let label: String = label.chars().filter(|c| c.is_ascii_graphic()).take(8).collect();
            if label.is_empty() {
                continue;
            }
            let item = &map[key];
            let percent = item["used_percentage"]
                .as_f64()
                .or_else(|| item["used_percent"].as_f64())
                .or_else(|| item["utilization"].as_f64());
            let Some(percent) = percent else { continue };
            let rounded = percent.round().clamp(0.0, 999.0) as u32;
            parts.push(format!("{label} {rounded}%"));
            let resets_at = item["resets_at"].as_u64();
            limits.push(json!({ "label": label, "percent": rounded, "resets_at": resets_at }));
        }
    }
    let line = if parts.is_empty() {
        model.to_string()
    } else {
        format!("{model} · {}", parts.join(" · "))
    };
    (line, limits)
}

fn post(port: u16, token: &str, body: &Value) -> Result<(), ()> {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream =
        TcpStream::connect_timeout(&address, Duration::from_millis(250)).map_err(|_| ())?;
    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let body = body.to_string();
    let request = format!(
        "POST /event HTTP/1.1\r\nhost: 127.0.0.1\r\nx-deckflux-token: {token}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).map_err(|_| ())?;
    stream.flush().map_err(|_| ())?;
    let mut reply = [0u8; 64];
    let _ = stream.read(&mut reply);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_claude_code_hook_events_to_phases() {
        assert_eq!(hook_phase(r#"{"hook_event_name":"SessionStart"}"#), Some("idle"));
        assert_eq!(hook_phase(r#"{"hook_event_name":"UserPromptSubmit"}"#), Some("working"));
        assert_eq!(hook_phase(r#"{"hook_event_name":"PermissionRequest"}"#), Some("waiting"));
        assert_eq!(hook_phase(r#"{"hook_event_name":"PostToolUse"}"#), Some("working"));
        assert_eq!(hook_phase(r#"{"hook_event_name":"PostToolUseFailure"}"#), Some("working"));
        assert_eq!(hook_phase(r#"{"hook_event_name":"Stop"}"#), Some("done"));
        assert_eq!(hook_phase(r#"{"hook_event_name":"SessionEnd"}"#), Some("clear"));
        assert_eq!(
            hook_phase(
                r#"{"hook_event_name":"Notification","notification_type":"permission_prompt"}"#
            ),
            Some("waiting")
        );
        assert_eq!(
            hook_phase(r#"{"hook_event_name":"Notification","notification_type":"idle_prompt"}"#),
            Some("done")
        );
        assert_eq!(hook_phase(r#"{"hook_event_name":"PreToolUse"}"#), Some("working"));
        assert_eq!(hook_phase("not json"), None);
    }

    #[test]
    fn reads_status_line_limits_and_prints_a_compact_line() {
        let input = r#"{
            "model": { "display_name": "Claude Opus" },
            "rate_limits": {
                "seven_day": { "used_percentage": 41.2 },
                "five_hour": { "used_percentage": 23.5 }
            }
        }"#;
        let (line, limits) = statusline(input, "claude");
        assert_eq!(line, "Claude Opus · 5h 24% · 7d 41%");
        assert_eq!(limits.len(), 2);
        assert_eq!(limits[0]["label"], "5h");
        assert_eq!(limits[0]["percent"], 24);
        let (line, limits) = statusline("{}", "codex");
        assert_eq!(line, "Codex");
        assert!(limits.is_empty());
    }
}

#[cfg(test)]
mod more_tests {
    #[test]
    fn status_line_handles_unknown_and_missing_limits() {
        let (line, limits) = super::statusline(
            r#"{"model":{"display_name":"Claude"},"rate_limits":{"weekly":{"utilization":0.5},"bad":{}}}"#,
            "claude",
        );
        assert_eq!(line, "Claude · weekly 1%");
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0]["label"], "weekly");
    }
}
