//! What live tiles read from outside: a program's output, a web address, the
//! weather. Every call may take seconds, so the application asks on its own thread.

use std::{
    io::Read,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use crate::ExecuteError;

const TIMEOUT: Duration = Duration::from_secs(10);
/// As much of an answer as is read; a tile shows only a few words of it.
const LIMIT: u64 = 1024 * 1024;

/// The first lines the program prints. It is stopped after ten seconds.
pub fn command_output(program: &str, args: &[String]) -> Result<String, ExecuteError> {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn()?;
    let out = child.stdout.take().ok_or("error.noOutput")?;
    // Read on a thread: a program that prints nothing must not hold us forever.
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut text = Vec::new();
        let _ = out.take(4096).read_to_end(&mut text);
        let _ = sender.send(String::from_utf8_lossy(&text).into_owned());
    });
    let text = receiver.recv_timeout(TIMEOUT);
    // One that talks on after the first lines, or has hung, is not waited for.
    let end = Instant::now() + Duration::from_millis(500);
    while child.try_wait()?.is_none() && Instant::now() < end {
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    let lines: Vec<_> =
        text?.lines().map(str::trim).filter(|l| !l.is_empty()).take(3).map(String::from).collect();
    Ok(lines.join("\n"))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .build()
        .into()
}

/// The status code of a web address and how long the answer took.
pub fn url_status(url: &str) -> Result<(u16, Duration), ExecuteError> {
    let start = Instant::now();
    let response = agent().get(url).header("user-agent", "DeckFlux").call()?;
    Ok((response.status().as_u16(), start.elapsed()))
}

fn json(url: &str) -> Result<Value, ExecuteError> {
    let mut response = agent().get(url).header("user-agent", "DeckFlux").call()?;
    if !response.status().is_success() {
        return Err(format!("error.webhook|{}", response.status()).into());
    }
    let mut text = String::new();
    response.body_mut().as_reader().take(LIMIT).read_to_string(&mut text)?;
    Ok(serde_json::from_str(&text)?)
}

/// `data.0.price` as the text of that value.
fn pick(mut value: &Value, path: &str) -> Option<String> {
    for part in path.split('.').filter(|p| !p.is_empty()) {
        value = match value {
            Value::Array(items) => items.get(part.parse::<usize>().ok()?)?,
            other => other.get(part)?,
        };
    }
    match value {
        Value::String(text) => Some(text.chars().take(60).collect()),
        Value::Number(n) => match n.as_f64() {
            // Long fractions do not fit a key.
            Some(f) if f.fract() != 0.0 => Some(format!("{:.2}", f)),
            _ => Some(n.to_string()),
        },
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The value at `path` in the JSON document at `url`.
pub fn json_value(url: &str, path: &str) -> Result<String, ExecuteError> {
    pick(&json(url)?, path).ok_or_else(|| "error.noValue".into())
}

/// Percent-encodes a query value.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => char::from(b).into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A town that answers to a name.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Place {
    pub name: String,
    pub region: String,
    pub country: String,
    /// `latitude,longitude`, as a weather tile keeps it.
    pub at: String,
    population: u64,
}

/// The places called `name`, largest first. `language` is the one the name is
/// written in: without it Open-Meteo finds "Warszawa" only as a district in Ohio.
pub fn find_places(name: &str, language: &str) -> Result<Vec<Place>, ExecuteError> {
    let found = json(&format!(
        "https://geocoding-api.open-meteo.com/v1/search?count=10&name={}&language={}",
        encode(name),
        encode(language)
    ))?;
    Ok(places(&found))
}

fn places(found: &Value) -> Vec<Place> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let mut places: Vec<Place> = found["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let (lat, lon) = (p["latitude"].as_f64()?, p["longitude"].as_f64()?);
            Some(Place {
                name: text(&p["name"]),
                region: text(&p["admin1"]),
                country: text(&p["country"]),
                at: format!("{lat},{lon}"),
                population: p["population"].as_u64().unwrap_or(0),
            })
        })
        .collect();
    // Stable, so places without a number stay as Open-Meteo ranked them.
    places.sort_by_key(|p| std::cmp::Reverse(p.population));
    places
}

/// Degrees Celsius and the WMO weather code now, from Open-Meteo
/// (<https://open-meteo.com>, free for non-commercial use, no key). Without a
/// chosen place in `at`, the largest one called `city` is taken.
pub fn weather(city: &str, at: &str, language: &str) -> Result<(f64, u8), ExecuteError> {
    let chosen = at
        .split_once(',')
        .and_then(|(lat, lon)| Some((lat.parse::<f64>().ok()?, lon.parse::<f64>().ok()?)));
    let (lat, lon) = match chosen {
        Some(place) => place,
        None => {
            let best = find_places(city, language)?.into_iter().next().ok_or("error.noPlace")?;
            let (lat, lon) = best.at.split_once(',').ok_or("error.noPlace")?;
            (lat.parse().map_err(|_| "error.noPlace")?, lon.parse().map_err(|_| "error.noPlace")?)
        }
    };
    let now = json(&format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code"
    ))?;
    let current = &now["current"];
    let degrees = current["temperature_2m"].as_f64().ok_or("error.noValue")?;
    Ok((degrees, current["weather_code"].as_u64().unwrap_or(0) as u8))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn follows_a_path_into_json() {
        let value = json!({ "data": [{ "price": 12.3456, "name": "x" }], "n": 7 });
        assert_eq!(pick(&value, "data.0.price").as_deref(), Some("12.35"));
        assert_eq!(pick(&value, "data.0.name").as_deref(), Some("x"));
        assert_eq!(pick(&value, "n").as_deref(), Some("7"));
        assert_eq!(pick(&value, "data.1.price"), None);
        assert_eq!(pick(&value, "data"), None);
    }

    #[test]
    fn puts_the_largest_place_first() {
        let place = |name: &str, people: Option<u64>| json!({ "name": name, "latitude": 1.5, "longitude": -2.0, "population": people });
        let found = json!({ "results": [place("a district", None), place("the city", Some(9))] });
        let found = places(&found);
        assert_eq!((found[0].name.as_str(), found[0].at.as_str()), ("the city", "1.5,-2"));
        assert!(places(&json!({})).is_empty());
    }

    #[test]
    fn encodes_a_town() {
        assert_eq!(encode("Łódź a&b"), "%C5%81%C3%B3d%C5%BA%20a%26b");
    }

    #[test]
    fn reads_what_a_program_prints() {
        let (program, args) = if cfg!(windows) {
            ("cmd", ["/C", "echo one& echo.& echo two"].map(String::from).to_vec())
        } else {
            ("sh", ["-c", "echo one; echo; echo two"].map(String::from).to_vec())
        };
        assert_eq!(command_output(program, &args).unwrap(), "one\ntwo");
    }
}
