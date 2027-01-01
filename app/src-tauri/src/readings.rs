//! What the live screens show: the computer's statistics and the feeds. Each is
//! read only while a screen shows it, and no oftener than it changes.

use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

use deckflux_core::{Action, Gauge, Stat};
use deckflux_platform::Card;

use crate::{
    art::Art,
    feeds::{Feeds, Reading},
    i18n,
    tile::{self, Chart, HISTORY, Overlay},
};

/// The last reading of one source.
struct Cache<T>(Option<(Instant, Option<T>)>);

impl<T> Default for Cache<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Clone> Cache<T> {
    /// The last reading if it is younger than `seconds`, else a new one.
    fn get(&mut self, seconds: u64, read: impl FnOnce() -> Option<T>) -> Option<T> {
        match &self.0 {
            Some((at, value)) if at.elapsed() < Duration::from_secs(seconds) => value.clone(),
            _ => {
                let value = read();
                self.0 = Some((Instant::now(), value.clone()));
                value
            }
        }
    }
}

/// One statistic: what to write, the number the thresholds compare with, how
/// full a gauge is, and how often it is read.
struct Sample {
    text: String,
    value: f64,
    /// Out of 1; `None` scales by the highest value seen.
    part: Option<f64>,
    seconds: u64,
}

fn percent(value: u8, seconds: u64) -> Sample {
    let value = f64::from(value);
    Sample { text: format!("{value}%"), value, part: Some(value / 100.0), seconds }
}

const GB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Gigabytes, and how full the gauge is when the total is known.
fn gigabytes(bytes: u64, total: Option<u64>, seconds: u64) -> Sample {
    let value = bytes as f64 / GB;
    let text = if value < 100.0 { format!("{value:.1} GB") } else { format!("{value:.0} GB") };
    let part = total.map(|t| bytes as f64 / t.max(1) as f64);
    Sample { text, value, part, seconds }
}

/// Bytes a second in the largest unit that keeps the number short.
fn speed(bytes: u64) -> Sample {
    let text = match bytes {
        1_000_000.. => format!("{:.1} MB/s", bytes as f64 / 1e6),
        _ => format!("{} kB/s", bytes / 1000),
    };
    Sample { text, value: bytes as f64 / 1e6, part: None, seconds: 2 }
}

/// `3d 4h`, or `4:05` in the first day.
fn uptime(seconds: u64) -> Sample {
    let (days, hours, minutes) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60);
    let text = if days > 0 { format!("{days}d {hours}h") } else { format!("{hours}:{minutes:02}") };
    Sample { text, value: seconds as f64 / 3600.0, part: None, seconds: 30 }
}

/// What the live screens of one deck read.
pub struct Load {
    pub feeds: Feeds,
    system: deckflux_platform::Load,
    processor: Cache<(u8, u8)>,
    memory: Cache<(u64, u64)>,
    drive: Cache<u8>,
    free: Cache<u64>,
    counters: deckflux_platform::Gpu,
    busy: Cache<u8>,
    video: Cache<u64>,
    watts: Cache<u32>,
    card: Cache<Card>,
    network: deckflux_platform::Network,
    traffic: Cache<(u64, u64)>,
    battery: Cache<u8>,
    up: Cache<u64>,
    /// Which programs have a window.
    open: HashMap<String, Cache<bool>>,
    /// The last readings of the statistics shown as a graph or a ring.
    history: HashMap<Stat, (Instant, VecDeque<f64>)>,
}

impl Load {
    pub fn new(feeds: Feeds) -> Self {
        Self {
            feeds,
            system: Default::default(),
            processor: Default::default(),
            memory: Default::default(),
            drive: Default::default(),
            free: Default::default(),
            counters: Default::default(),
            busy: Default::default(),
            video: Default::default(),
            watts: Default::default(),
            card: Default::default(),
            network: Default::default(),
            traffic: Default::default(),
            battery: Default::default(),
            up: Default::default(),
            open: HashMap::new(),
            history: HashMap::new(),
        }
    }

    pub fn is_open(&mut self, program: &str) -> bool {
        let cache = self.open.entry(program.into()).or_default();
        cache.get(2, || Some(deckflux_platform::is_open(program))) == Some(true)
    }

    fn card(&mut self) -> Card {
        self.card.get(2, || Some(deckflux_platform::card())).unwrap_or_default()
    }

    fn sample(&mut self, stat: Stat) -> Option<Sample> {
        let processor = |load: &mut Self| load.processor.get(1, || load.system.read());
        Some(match stat {
            Stat::Cpu => percent(processor(self)?.0, 1),
            Stat::Ram => percent(processor(self)?.1, 1),
            Stat::RamUsed => {
                let (used, total) = self.memory.get(2, deckflux_platform::memory)?;
                gigabytes(used, Some(total), 2)
            }
            // The drive fills slowly and costs more to ask.
            Stat::Disk => percent(self.drive.get(10, deckflux_platform::disk_used)?, 10),
            Stat::DiskFree => {
                let bytes = self.free.get(10, deckflux_platform::disk_free)?;
                gigabytes(bytes, None, 10)
            }
            Stat::Gpu => percent(self.busy.get(2, || self.counters.usage())?, 2),
            Stat::Vram => {
                let used = self.video.get(2, || self.counters.memory_used())?;
                gigabytes(used, self.card().memory, 2)
            }
            Stat::GpuTemp => {
                let t = f64::from(self.card().temperature?);
                Sample { text: format!("{t}°C"), value: t, part: Some(t / 100.0), seconds: 2 }
            }
            // Most cards say which part of their limit they draw; AMD's say watts
            // instead, and only through AMD's own library.
            Stat::GpuPower => match self.card().power {
                Some(power) => percent(power, 2),
                None => {
                    let watts = self.watts.get(2, || self.counters.watts())?;
                    let value = f64::from(watts);
                    Sample { text: format!("{watts} W"), value, part: None, seconds: 2 }
                }
            },
            Stat::GpuFan => {
                let rpm = self.card().fan?;
                let value = f64::from(rpm);
                Sample { text: format!("{rpm} rpm"), value, part: None, seconds: 2 }
            }
            // Asked over the network, so it goes through a feed.
            Stat::CpuTemp => {
                let reading = self.feeds.get("cpu-temp".into(), Duration::from_secs(3), || {
                    let t = deckflux_platform::cpu_temperature();
                    let text = t.map_or_else(String::new, |t| t.to_string());
                    (Reading { text, alert: None, sky: None }, t.is_some())
                })?;
                let t: f64 = reading.text.parse().ok()?;
                Sample { text: format!("{t}°C"), value: t, part: Some(t / 100.0), seconds: 3 }
            }
            Stat::Download | Stat::Upload => {
                let (down, up) = self.traffic.get(2, || self.network.read())?;
                speed(if stat == Stat::Download { down } else { up })
            }
            Stat::Battery => percent(self.battery.get(30, deckflux_platform::battery)?, 30),
            Stat::Uptime => uptime(self.up.get(30, deckflux_platform::uptime)?),
        })
    }

    /// The screen of a statistic.
    pub fn monitor(
        &mut self,
        stat: Stat,
        gauge: Gauge,
        warn: Option<u32>,
        alarm: Option<u32>,
    ) -> Overlay {
        let Some(sample) = self.sample(stat) else {
            return Overlay { text: Some("-".into()), ..Overlay::default() };
        };
        let chart = (gauge != Gauge::Number).then(|| {
            let (last, values) = self.history.entry(stat).or_insert_with(|| {
                let now = Instant::now();
                (now, VecDeque::from([sample.value]))
            });
            if last.elapsed() >= Duration::from_secs(sample.seconds) {
                *last = Instant::now();
                values.push_back(sample.value);
                if values.len() > HISTORY {
                    values.pop_front();
                }
            }
            let highest = values.iter().copied().fold(sample.value, f64::max).max(1e-9);
            // Without a scale of its own, the highest value fills it.
            let scale = sample.part.map_or(1.0 / highest, |p| {
                if sample.value > 0.0 { p / sample.value } else { 0.01 }
            });
            let percent = |v: f64| (v * scale * 100.0).round().clamp(0.0, 100.0) as u8;
            match gauge {
                Gauge::Graph => Chart::Graph(values.iter().map(|v| percent(*v)).collect()),
                Gauge::Ring => Chart::Ring(percent(sample.value)),
                Gauge::Needle => Chart::Needle(percent(sample.value)),
                _ => Chart::Bar(percent(sample.value)),
            }
        });
        let alert = alert(stat.low_is_bad(), sample.value, warn, alarm);
        if let Some(Chart::Needle(percent)) = chart {
            let art = Some(Art::Needle { percent, text: sample.text });
            return Overlay { alert, art, ..Overlay::default() };
        }
        Overlay { alert, text: Some(sample.text), chart, ..Overlay::default() }
    }
}

fn alert(low: bool, value: f64, warn: Option<u32>, alarm: Option<u32>) -> Option<[u8; 3]> {
    let passed = |limit: Option<u32>| {
        limit.is_some_and(|l| if low { value <= f64::from(l) } else { value >= f64::from(l) })
    };
    if passed(alarm) { Some(tile::ALARM) } else { passed(warn).then_some(tile::WARN) }
}

/// The kind of weather a WMO code stands for, as a locale key.
fn sky(code: u8) -> &'static str {
    match code {
        0 => "weather.clear",
        1..=3 => "weather.cloudy",
        45 | 48 => "weather.fog",
        51..=67 | 80..=82 => "weather.rain",
        71..=77 | 85 | 86 => "weather.snow",
        95.. => "weather.storm",
        _ => "weather.cloudy",
    }
}

/// The screen of a tile that reads from outside.
pub fn face_of_feed(
    feeds: &Feeds,
    action: Action,
    language: Option<&str>,
    system: &str,
    face: &str,
) -> Overlay {
    let word = |key| i18n::text(language, system, key);
    // The words depend on the language, so it is part of the question.
    let key = format!("{action:?}{language:?}");
    let answer = |text: String| Reading { text, alert: None, sky: None };
    let failed = || (Reading { text: "!".into(), alert: Some(tile::ALARM), sky: None }, false);
    let seconds = |every: u32, usual: u32, least: u32| {
        Duration::from_secs(u64::from(if every == 0 { usual } else { every.max(least) }))
    };
    let reading = match action {
        Action::Command { program, args, every } if !program.is_empty() => {
            feeds.get(key, seconds(every, 10, 2), move || {
                deckflux_platform::command_output(&program, &args)
                    .map_or_else(|_| failed(), |text| (answer(text), true))
            })
        }
        Action::Status { url } if !url.is_empty() => {
            let down = word("tile.down");
            feeds.get(key, Duration::from_secs(30), move || {
                match deckflux_platform::url_status(&url) {
                    Ok((code, time)) if code < 400 => {
                        (answer(format!("{} ms", time.as_millis())), true)
                    }
                    Ok((code, _)) => (
                        Reading { text: code.to_string(), alert: Some(tile::ALARM), sky: None },
                        false,
                    ),
                    Err(_) => (Reading { text: down, alert: Some(tile::ALARM), sky: None }, false),
                }
            })
        }
        Action::Value { url, path, unit, every } if !url.is_empty() => {
            feeds.get(key, seconds(every, 60, 5), move || {
                deckflux_platform::json_value(&url, &path)
                    .map_or_else(|_| failed(), |value| (answer(format!("{value}{unit}")), true))
            })
        }
        Action::Weather { city, at } if !city.is_empty() => {
            let spoken = word("calendar.language");
            let words: HashMap<_, _> = [0, 2, 45, 61, 71, 95]
                .map(|code| (sky(code), word(sky(code))))
                .into_iter()
                .collect();
            feeds.get(key, Duration::from_secs(900), move || {
                deckflux_platform::weather(&city, &at, &spoken).map_or_else(
                    |_| failed(),
                    |(degrees, code)| {
                        let words = words.get(sky(code)).cloned().unwrap_or_default();
                        let text = format!("{}°C\n{words}", degrees.round());
                        (Reading { text, alert: None, sky: Some(code) }, true)
                    },
                )
            })
        }
        Action::NowPlaying => feeds.get(key, Duration::from_secs(2), move || {
            let text = deckflux_platform::now_playing()
                .map_or_else(|| "-".into(), |(title, artist)| format!("{title}\n{artist}"));
            (answer(text), true)
        }),
        _ => None,
    };
    let Some(reading) = reading else {
        return Overlay { text: Some("…".into()), ..Overlay::default() };
    };
    // The drawn sky is the usual face of a forecast; "text" writes it in words.
    let art = reading.sky.filter(|_| face != "text").map(|code| {
        let degrees = reading.text.lines().next().unwrap_or_default().to_string();
        Art::Weather { code, text: degrees }
    });
    let text = art.is_none().then_some(reading.text);
    Overlay { text, art, alert: reading.alert, ..Overlay::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_work_in_both_directions() {
        assert_eq!(alert(false, 50.0, Some(70), Some(90)), None);
        assert_eq!(alert(false, 75.0, Some(70), Some(90)), Some(tile::WARN));
        assert_eq!(alert(false, 95.0, Some(70), Some(90)), Some(tile::ALARM));
        assert_eq!(alert(true, 15.0, Some(30), Some(10)), Some(tile::WARN));
        assert_eq!(alert(true, 8.0, Some(30), Some(10)), Some(tile::ALARM));
    }
}
