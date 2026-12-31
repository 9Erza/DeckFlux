//! Graphics card readings, as Task Manager gets them: any maker's card, no
//! administrator rights and no extra driver.

use std::collections::HashMap;

use ::windows::{
    Wdk::Graphics::Direct3D::{
        D3DKMT_ADAPTER_PERFDATA, D3DKMT_ADAPTERINFO, D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS2,
        D3DKMT_QUERYADAPTERINFO, D3DKMT_SEGMENTSIZEINFO, D3DKMTCloseAdapter, D3DKMTEnumAdapters2,
        D3DKMTQueryAdapterInfo, KMTQAITYPE_ADAPTERPERFDATA, KMTQAITYPE_GETSEGMENTSIZE,
        KMTQUERYADAPTERINFOTYPE,
    },
    Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW,
    },
    core::{PCWSTR, w},
};

/// A performance counter, opened on first use.
#[derive(Clone, Copy)]
struct Counter(PDH_HQUERY, PDH_HCOUNTER);

/// The performance counters behind the usage and memory readings.
#[derive(Default)]
pub struct Gpu {
    engine: Option<Counter>,
    memory: Option<Counter>,
}

impl Gpu {
    /// Percent of the busiest card's 3D engine. Measured since the previous
    /// call, so the first one returns `None`.
    pub fn usage(&mut self) -> Option<u8> {
        let Some(counter) = self.engine else {
            self.engine = open(w!("\\GPU Engine(*engtype_3D)\\Utilization Percentage"));
            // SAFETY: the query was just opened.
            unsafe { PdhCollectQueryData(self.engine?.0) };
            return None;
        };
        busiest(counter.read()?.into_iter())
    }

    /// Bytes of its own memory the fullest card uses.
    pub fn memory_used(&mut self) -> Option<u64> {
        if self.memory.is_none() {
            self.memory = open(w!("\\GPU Adapter Memory(*)\\Dedicated Usage"));
        }
        let samples = self.memory?.read()?;
        samples.into_iter().map(|(_, bytes)| bytes as u64).max()
    }
}

impl Counter {
    /// Collects and returns every instance with its value.
    fn read(self) -> Option<Vec<(String, f64)>> {
        let Counter(query, counter) = self;
        // SAFETY: handles from `open`; the buffer has the size Windows asked for,
        // and its names point into that same buffer.
        unsafe {
            if PdhCollectQueryData(query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0, 0);
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            // Whole items, so that the buffer is aligned for them.
            let item = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); size as usize / item + 1];
            let items = buffer.as_mut_ptr();
            if PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(items),
            ) != 0
            {
                return None;
            }
            let samples = buffer.iter().take(count as usize).filter_map(|i| {
                Some((i.szName.to_string().ok()?, i.FmtValue.Anonymous.doubleValue))
            });
            Some(samples.collect())
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        for Counter(query, _) in [self.engine, self.memory].into_iter().flatten() {
            // SAFETY: an open query, closed once.
            unsafe { PdhCloseQuery(query) };
        }
    }
}

fn open(path: PCWSTR) -> Option<Counter> {
    let (mut query, mut counter) = (PDH_HQUERY::default(), PDH_HCOUNTER::default());
    // SAFETY: both handles are written by these calls before they are used.
    unsafe {
        if PdhOpenQueryW(None, 0, &mut query) != 0 {
            return None;
        }
        if PdhAddEnglishCounterW(query, path, 0, &mut counter) != 0 {
            PdhCloseQuery(query);
            return None;
        }
    }
    Some(Counter(query, counter))
}

/// Adds up each card's programs (`pid_1_luid_0x0_0x1_phys_0_eng_0_...`) and
/// takes the busiest card.
fn busiest(samples: impl Iterator<Item = (String, f64)>) -> Option<u8> {
    let mut cards: HashMap<String, f64> = HashMap::new();
    for (name, value) in samples {
        let card = name.split_once("_luid_").map_or("", |(_, rest)| rest);
        let card = card.split("_eng_").next().unwrap_or_default();
        *cards.entry(card.into()).or_default() += value;
    }
    let most = cards.into_values().reduce(f64::max)?;
    Some(most.round().clamp(0.0, 100.0) as u8)
}

/// What the card with the most of its own memory, or else the warmest one,
/// reports. A field it does not report is `None`.
#[derive(Clone, Copy, Default)]
pub struct Card {
    /// Degrees Celsius.
    pub temperature: Option<u8>,
    /// Percent of its power limit.
    pub power: Option<u8>,
    /// Turns a minute.
    pub fan: Option<u32>,
    /// Bytes of its own memory.
    pub memory: Option<u64>,
}

/// # Safety
/// `data` must be the structure that `kind` asks for.
unsafe fn ask<T>(adapter: u32, kind: KMTQUERYADAPTERINFOTYPE, data: &mut T) -> bool {
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: adapter,
        Type: kind,
        pPrivateDriverData: std::ptr::from_mut(data).cast(),
        PrivateDriverDataSize: size_of::<T>() as u32,
    };
    // SAFETY: the buffer is `data`, of the size given.
    unsafe { D3DKMTQueryAdapterInfo(&mut query) }.is_ok()
}

pub fn card() -> Card {
    let mut list = [D3DKMT_ADAPTERINFO::default(); 16];
    let mut adapters =
        D3DKMT_ENUMADAPTERS2 { NumAdapters: list.len() as u32, pAdapters: list.as_mut_ptr() };
    // SAFETY: the list holds as many entries as announced.
    if unsafe { D3DKMTEnumAdapters2(&mut adapters) }.is_err() {
        return Card::default();
    }
    let mut best = Card::default();
    for adapter in list.iter().take(adapters.NumAdapters as usize) {
        let mut data = D3DKMT_ADAPTER_PERFDATA::default();
        let mut size = D3DKMT_SEGMENTSIZEINFO::default();
        // SAFETY: each buffer matches the asked type; each listed adapter was
        // opened by the enumeration and is closed here.
        let (perf, sized) = unsafe {
            let perf = ask(adapter.hAdapter, KMTQAITYPE_ADAPTERPERFDATA, &mut data);
            let sized = ask(adapter.hAdapter, KMTQAITYPE_GETSEGMENTSIZE, &mut size);
            let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: adapter.hAdapter });
            (perf, sized)
        };
        // Tenths of a degree and of a percent.
        let temperature = u8::try_from(data.Temperature / 10).ok().filter(|t| perf && *t > 0);
        if temperature.is_none() {
            continue;
        }
        let card = Card {
            temperature,
            power: u8::try_from(data.Power / 10).ok().filter(|p| *p > 0),
            fan: perf.then_some(data.FanRPM),
            memory: Some(size.DedicatedVideoMemorySize).filter(|m| sized && *m > 0),
        };
        if (card.memory, card.temperature) > (best.memory, best.temperature) {
            best = card;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_programs_per_card() {
        let sample = |pid, card, value| (format!("pid_{pid}_luid_0x0_{card}_phys_0_eng_0"), value);
        let samples = [sample(1, "a", 30.0), sample(2, "a", 25.0), sample(1, "b", 40.0)];
        assert_eq!(busiest(samples.into_iter()), Some(55));
        assert_eq!(busiest(std::iter::empty()), None);
    }

    /// Prints what this computer answers and how long asking takes.
    #[test]
    #[ignore]
    fn show_this_computer() {
        let mut gpu = Gpu::default();
        gpu.usage();
        let mut network = crate::Network::default();
        network.read();
        std::thread::sleep(std::time::Duration::from_secs(1));
        for _ in 0..3 {
            let start = std::time::Instant::now();
            let usage = (gpu.usage(), gpu.memory_used());
            let middle = std::time::Instant::now();
            let c = card();
            let heat = (c.temperature, c.power, c.fan, c.memory);
            println!(
                "usage {usage:?} {:?}, temperature {heat:?} {:?}",
                middle - start,
                middle.elapsed()
            );
            let start = std::time::Instant::now();
            println!("network bytes/s {:?} {:?}", network.read(), start.elapsed());
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
}
