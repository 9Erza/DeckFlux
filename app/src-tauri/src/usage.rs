//! Limits and token counts of AI coding tools, asked from their own command line
//! programs and local files. No sign-in data is read.
//!
//! Nothing runs until a tile asks, and then at most once in five minutes.

use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, OnceLock, mpsc},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use chrono::{DateTime, Local, Utc};
use serde_json::Value;

use crate::agents::Limit;

const EVERY: Duration = Duration::from_secs(300);
const TIMEOUT: Duration = Duration::from_secs(40);
/// Set for our own `claude` run, so its hooks do not report it as a session.
pub const POLL_ENV: &str = "DECKFLUX_POLL";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub limits: Vec<Limit>,
    /// Tokens used today (Codex, OpenCode) or in the last 24 hours (Claude Code).
    pub tokens: Option<u64>,
    /// A locale key saying why there are no limits.
    pub problem: Option<&'static str>,
}

#[derive(Default)]
struct Entry {
    usage: Usage,
    asked: Option<Instant>,
    refreshing: bool,
    request_id: u64,
}

fn cache() -> &'static Mutex<HashMap<String, Entry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Entry>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Forgets when the tools were asked, so the next look asks again.
pub fn refresh() {
    for entry in cache().lock().unwrap_or_else(|e| e.into_inner()).values_mut() {
        entry.asked = None;
        entry.refreshing = true;
    }
}

/// Whether the tool's command line program is installed.
pub fn installed(tool: &str) -> bool {
    program(tool).is_some()
}

fn program(tool: &str) -> Option<PathBuf> {
    match tool {
        "antigravity" => {
            let local = std::env::var_os("LOCALAPPDATA");
            find("agy", local.map(|p| PathBuf::from(p).join("agy").join("bin")))
        }
        "claude" | "codex" | "opencode" => find(tool, None),
        _ => None,
    }
}

/// Current usage and whether a background refresh is currently in flight.
pub fn status(tool: &str) -> (Usage, bool) {
    status_with(tool, "", fetch_tool)
}

fn fetch_tool(tool: &str, pool: &str) -> Usage {
    match tool {
        "claude" => claude(),
        "codex" => codex(),
        "opencode" => opencode(),
        _ => antigravity(pool),
    }
}

/// What is known now; starts a refresh in the background when that is old.
/// `pool` picks Antigravity's model group: empty for Gemini, `3p` for the others.
pub fn get(tool: &str, pool: &str) -> Usage {
    status_with(tool, pool, fetch_tool).0
}

fn status_with(
    tool: &str,
    pool: &str,
    fetcher: fn(&str, &str) -> Usage,
) -> (Usage, bool) {
    if !matches!(tool, "claude" | "codex" | "antigravity" | "opencode") {
        return (Usage::default(), false);
    }
    let pool = if tool != "antigravity" {
        ""
    } else if pool == "3p" {
        "3p"
    } else {
        "gemini"
    };
    let key = format!("{tool}/{pool}");
    let mut cache = cache().lock().unwrap_or_else(|e| e.into_inner());
    let entry = cache.entry(key.clone()).or_default();
    if entry.asked.is_none_or(|at| at.elapsed() >= EVERY) {
        entry.asked = Some(Instant::now());
        entry.refreshing = true;
        entry.request_id += 1;
        let request_id = entry.request_id;
        let tool = tool.to_string();
        thread::spawn(move || {
            let usage = fetcher(&tool, pool);
            let mut cache = self::cache().lock().unwrap_or_else(|e| e.into_inner());
            let entry = cache.entry(key).or_default();
            if entry.request_id == request_id {
                entry.refreshing = false;
            }
            if entry.usage != usage {
                entry.usage = usage;
                drop(cache);
                deckflux_platform::live().touch();
            }
        });
    }
    (entry.usage.clone(), entry.refreshing)
}

/// Finds a program on the path, also as the `.cmd` shim that npm installs.
fn find(name: &str, also: Option<PathBuf>) -> Option<PathBuf> {
    let names: &[String] = &if cfg!(windows) {
        vec![format!("{name}.exe"), format!("{name}.cmd")]
    } else {
        vec![name.to_string()]
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(also)
        .flat_map(|folder| names.iter().map(move |n| folder.join(n)))
        .find(|file| file.is_file())
}

/// Runs a program, feeds it `input`, and returns its output once `done` accepts
/// it or the program ends. A program that hangs is stopped.
fn run(program: &Path, args: &[&str], input: &str, done: fn(&str) -> bool) -> Option<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(std::env::temp_dir())
        .env(POLL_ENV, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    let _ = stdin.write_all(input.as_bytes());
    // A server keeps talking only while its input is open.
    let stdin = (!input.is_empty()).then_some(stdin);
    let out = child.stdout.take()?;
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(out.take(4 << 20));
        let mut text = String::new();
        while reader.read_line(&mut text).is_ok_and(|n| n > 0) {
            if done(&text) {
                break;
            }
        }
        let _ = sender.send(text);
    });
    let text = receiver.recv_timeout(TIMEOUT).ok();
    drop(stdin);
    let end = Instant::now() + Duration::from_secs(2);
    while child.try_wait().ok()?.is_none() && Instant::now() < end {
        thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    text
}

// ---------------------------------------------------------------------------
// Codex: `codex app-server`.

const CODEX_ASK: &str = concat!(
    r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"deckflux","version":"1"}}}"#,
    "\n",
    r#"{"method":"initialized"}"#,
    "\n",
    r#"{"id":2,"method":"account/rateLimits/read"}"#,
    "\n",
    r#"{"id":3,"method":"account/usage/read"}"#,
    "\n",
);

fn answer(text: &str, id: u64) -> Option<Value> {
    text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find(|v| v["id"] == id)
}

fn codex() -> Usage {
    let Some(program) = program("codex") else { return missing() };
    let text = run(&program, &["app-server"], CODEX_ASK, |text| {
        answer(text, 2).is_some() && answer(text, 3).is_some()
    });
    let today = [Local::now().date_naive().to_string(), Utc::now().date_naive().to_string()];
    parse_codex(&text.unwrap_or_default(), &today)
}

fn window(minutes: u64) -> String {
    match minutes {
        m if m >= 1440 => format!("{}d", m / 1440),
        m => format!("{}h", (m / 60).max(1)),
    }
}

fn parse_codex(text: &str, today: &[String]) -> Usage {
    let mut usage = Usage::default();
    let limits = answer(text, 2).map(|v| v["result"]["rateLimits"].clone()).unwrap_or_default();
    for key in ["primary", "secondary"] {
        let item = &limits[key];
        let (Some(used), Some(minutes)) =
            (item["usedPercent"].as_f64(), item["windowDurationMins"].as_u64())
        else {
            continue;
        };
        usage.limits.push(Limit {
            label: window(minutes),
            percent: used.round().clamp(0.0, 100.0) as u32,
            resets_at: item["resetsAt"].as_u64(),
        });
    }
    usage.tokens = answer(text, 3).and_then(|v| {
        v["result"]["dailyUsageBuckets"]
            .as_array()?
            .iter()
            .find(|b| b["startDate"].as_str().is_some_and(|d| today.iter().any(|t| t == d)))?["tokens"]
            .as_u64()
    });
    if usage.limits.is_empty() {
        usage.problem = Some("agent.noLimits");
    }
    usage
}

// ---------------------------------------------------------------------------
// Antigravity: `agy usage --json`.

fn antigravity(pool: &str) -> Usage {
    let Some(program) = program("antigravity") else { return missing() };
    let text = run(&program, &["usage", "--json"], "", |_| false);
    parse_antigravity(&text.unwrap_or_default(), pool)
}

fn parse_antigravity(text: &str, pool: &str) -> Usage {
    let value: Value = serde_json::from_str(text).unwrap_or_default();
    let mut usage = Usage::default();
    let prefix = format!("{pool}-");
    for group in value["command"]["data"]["groups"].as_array().into_iter().flatten() {
        for bucket in group["buckets"].as_array().into_iter().flatten() {
            let id = bucket["id"].as_str().unwrap_or_default();
            let Some(left) = bucket["remaining_fraction"].as_f64() else { continue };
            if !id.starts_with(&prefix) {
                continue;
            }
            usage.limits.push(Limit {
                label: if bucket["window"] == "weekly" { "7d".into() } else { "5h".into() },
                percent: ((1.0 - left) * 100.0).round().clamp(0.0, 100.0) as u32,
                resets_at: bucket["reset_time"]
                    .as_str()
                    .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
                    .and_then(|t| u64::try_from(t.timestamp()).ok()),
            });
        }
    }
    usage.limits.sort_by_key(|l| l.label != "5h");
    if usage.limits.is_empty() {
        usage.problem = Some("agent.noLimits");
    }
    usage
}

// ---------------------------------------------------------------------------
// OpenCode: `opencode stats`. It has no limits of its own; its providers do.

fn opencode() -> Usage {
    let Some(program) = program("opencode") else { return missing() };
    // Standalone, so asking does not start or disturb the background service.
    let args = ["stats", "--days", "0", "--json", "--standalone"];
    parse_opencode(&run(&program, &args, "", |_| false).unwrap_or_default())
}

/// Today's input, output and reasoning tokens, cache reads left out.
fn parse_opencode(text: &str) -> Usage {
    let value: Value = serde_json::from_str(text).unwrap_or_default();
    let count = |key: &str| value["tokens"][key].as_u64();
    let tokens =
        count("input").zip(count("output")).map(|(i, o)| i + o + count("reasoning").unwrap_or(0));
    let problem = tokens.is_none().then_some("agent.noTokens");
    Usage { tokens, problem, ..Usage::default() }
}

fn missing() -> Usage {
    Usage { problem: Some("agent.noProgram"), ..Usage::default() }
}

// ---------------------------------------------------------------------------
// Claude Code: `claude -p /usage` for the limits, its transcripts for tokens.

fn claude() -> Usage {
    let mut usage = match program("claude") {
        Some(program) => {
            let args = ["-p", "/usage", "--no-session-persistence", "--strict-mcp-config"];
            parse_claude(&run(&program, &args, "", |_| false).unwrap_or_default())
        }
        None => missing(),
    };
    usage.tokens = claude_tokens();
    usage
}

/// Reads the text of `/usage`. Its wording is not a documented interface, so
/// anything unexpected gives no limits instead of a guess.
fn parse_claude(text: &str) -> Usage {
    let mut usage = Usage::default();
    for (title, label) in [("Current session", "5h"), ("Current week (all models)", "7d")] {
        let Some(at) = text.find(title) else { continue };
        let rest = &text[at + title.len()..];
        // The figure is on the title's line or the one under it.
        let near: Vec<&str> = rest.lines().take(3).collect();
        let near = near.join(" ");
        let Some(end) = near.find("% used") else { continue };
        let start = near[..end]
            .rfind(|c: char| !c.is_ascii_digit() && c != '.')
            .map_or(0, |i| i + near[i..].chars().next().map_or(1, char::len_utf8));
        let Ok(used) = near[start..end].parse::<f64>() else { continue };
        usage.limits.push(Limit {
            label: label.into(),
            percent: used.round().clamp(0.0, 100.0) as u32,
            resets_at: None,
        });
    }
    if usage.limits.is_empty() {
        let signed_out = text.contains("auth login") || text.contains("/login");
        usage.problem = Some(if signed_out { "agent.signIn" } else { "agent.noLimits" });
    }
    usage
}

#[derive(Default)]
struct Transcripts {
    /// Bytes already read of each file.
    read: HashMap<PathBuf, u64>,
    /// Tokens of each answer, which a transcript repeats over several lines.
    answers: HashMap<String, (i64, u64)>,
}

/// Input, output and cache writes of the last 24 hours, cache reads left out.
fn claude_tokens() -> Option<u64> {
    static SEEN: OnceLock<Mutex<Transcripts>> = OnceLock::new();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    let root = PathBuf::from(home).join(".claude").join("projects");
    let mut seen = SEEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let since = SystemTime::now().checked_sub(Duration::from_secs(86_400))?;
    let mut folders = vec![root];
    let mut active = std::collections::HashSet::new();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "jsonl")
                && meta.modified().is_ok_and(|t| t > since)
            {
                let from = seen.read.get(&path).copied().unwrap_or(0);
                if meta.len() > from {
                    let read = read_transcript(&path, from, &mut seen.answers);
                    seen.read.insert(path.clone(), from + read);
                }
                active.insert(path);
            }
        }
    }
    seen.read.retain(|path, _| active.contains(path));
    let since = since.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    seen.answers.retain(|_, (at, _)| *at >= since);
    Some(seen.answers.values().map(|(_, tokens)| tokens).sum())
}

/// Takes in the whole lines after `from`; returns how many bytes those were.
fn read_transcript(path: &Path, from: u64, answers: &mut HashMap<String, (i64, u64)>) -> u64 {
    let Ok(mut file) = fs::File::open(path) else { return 0 };
    if file.seek(SeekFrom::Start(from)).is_err() {
        return 0;
    }
    let mut reader = BufReader::new(file);
    let mut line = Vec::new();
    let mut read = 0;
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(n) if n > 0 && line.ends_with(b"\n") => read += n as u64,
            _ => return read,
        }
        if let Some((id, entry)) = transcript_line(&line) {
            answers.insert(id, entry);
        }
    }
}

fn transcript_line(line: &[u8]) -> Option<(String, (i64, u64))> {
    // Most lines are tool results; only answers carry a usage count.
    if !line.windows(8).any(|w| w == b"\"usage\":") {
        return None;
    }
    let value: Value = serde_json::from_slice(line).ok()?;
    let usage = value["message"]["usage"].as_object()?;
    let tokens = ["input_tokens", "output_tokens", "cache_creation_input_tokens"]
        .iter()
        .filter_map(|k| usage.get(*k)?.as_u64())
        .sum();
    let id = value["message"]["id"].as_str()?.to_string();
    let at = DateTime::parse_from_rfc3339(value["timestamp"].as_str()?).ok()?.timestamp();
    Some((id, (at, tokens)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_codex_limits_and_the_tokens_of_today() {
        let text = concat!(
            r#"{"id":1,"result":{}}"#,
            "\n",
            r#"{"id":3,"result":{"dailyUsageBuckets":[{"startDate":"2027-01-01","tokens":7}]}}"#,
            "\n",
            r#"{"id":2,"result":{"rateLimits":{"primary":{"usedPercent":100,"windowDurationMins":300,"resetsAt":9},"secondary":{"usedPercent":16,"windowDurationMins":10080}}}}"#,
        );
        let usage = parse_codex(text, &["2027-01-01".into()]);
        assert_eq!(usage.tokens, Some(7));
        assert_eq!(usage.limits[0], Limit { label: "5h".into(), percent: 100, resets_at: Some(9) });
        assert_eq!(usage.limits[1].label, "7d");
        assert_eq!(parse_codex("", &[]).problem, Some("agent.noLimits"));
    }

    #[test]
    fn reads_one_antigravity_pool_with_the_short_window_first() {
        let text = r#"{"command":{"data":{"groups":[
            {"buckets":[{"id":"gemini-weekly","window":"weekly","remaining_fraction":0.67,"reset_time":"1970-01-01T00:01:00Z"},
                        {"id":"gemini-5h","window":"5h","remaining_fraction":0.83}]},
            {"buckets":[{"id":"3p-5h","window":"5h","remaining_fraction":1}]}]}}}"#;
        let usage = parse_antigravity(text, "gemini");
        assert_eq!(usage.limits[0], Limit { label: "5h".into(), percent: 17, resets_at: None });
        assert_eq!(usage.limits[1], Limit { label: "7d".into(), percent: 33, resets_at: Some(60) });
        assert_eq!(parse_antigravity(text, "3p").limits.len(), 1);
    }

    #[test]
    fn reads_claude_usage_or_says_why_not() {
        let text =
            "Current session: 12% used · resets 5pm\nCurrent week (all models)\n███ 40.4% used\n";
        let limits = parse_claude(text).limits;
        assert_eq!((limits[0].percent, limits[1].percent), (12, 40));
        let out = "Failed to authenticate. Run `claude auth login` to sign in again";
        assert_eq!(parse_claude(out).problem, Some("agent.signIn"));
        assert_eq!(parse_claude("something new").problem, Some("agent.noLimits"));
    }

    #[test]
    fn reads_opencode_tokens_without_cache_reads() {
        let text = r#"{"tokens":{"input":5,"output":2,"reasoning":1,"cache":{"read":90}}}"#;
        assert_eq!(parse_opencode(text).tokens, Some(8));
        assert_eq!(parse_opencode("").problem, Some("agent.noTokens"));
    }

    #[test]
    fn counts_a_transcript_answer_once() {
        let line = br#"{"timestamp":"1970-01-01T00:00:05Z","message":{"id":"a","usage":{"input_tokens":2,"output_tokens":3,"cache_read_input_tokens":100}}}"#;
        assert_eq!(transcript_line(line), Some(("a".into(), (5, 5))));
        assert_eq!(transcript_line(br#"{"type":"user"}"#), None);
    }

    #[test]
    fn refresh_reports_checking_until_background_fetch_finishes() {
        fn slow_fetch(_: &str, _: &str) -> Usage {
            thread::sleep(Duration::from_millis(40));
            Usage { tokens: Some(42), ..Usage::default() }
        }
        {
            let mut map = cache().lock().unwrap();
            map.insert(
                "opencode/".into(),
                Entry {
                    usage: Usage { tokens: Some(1), ..Usage::default() },
                    asked: Some(Instant::now()),
                    refreshing: false,
                    request_id: 0,
                },
            );
        }
        refresh();
        let (before, checking) = status_with("opencode", "", slow_fetch);
        assert!(checking);
        assert_eq!(before.tokens, Some(1));
        for _ in 0..40 {
            let (cur, busy) = status_with("opencode", "", slow_fetch);
            if !busy && cur.tokens == Some(42) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("refresh did not complete");
    }
}

/// `cargo test -p deckflux ask_this_computer -- --ignored --nocapture`
#[cfg(test)]
#[test]
#[ignore = "asks the tools installed here, with the owner's accounts"]
fn ask_this_computer() {
    println!("codex {:?}", codex());
    println!("antigravity {:?}", antigravity("gemini"));
    println!("claude {:?}", claude());
    println!("opencode {:?}", opencode());
    println!("claude again {:?}", claude_tokens());
}
