//! Graphics card readings, as Task Manager gets them: any maker's card, no
//! administrator rights and no extra driver.

use std::collections::HashMap;

use ::windows::{
    Wdk::Graphics::Direct3D::{
        D3DKMT_ADAPTER_PERFDATA, D3DKMT_ADAPTERINFO, D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS2,
        D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter, D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo,
        KMTQAITYPE_ADAPTERPERFDATA,
    },
    Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW,
    },
    core::w,
};

/// The performance counter behind the usage reading, opened on first use.
#[derive(Default)]
pub struct Gpu(Option<(PDH_HQUERY, PDH_HCOUNTER)>);

impl Gpu {
    /// Percent of the busiest card's 3D engine. Measured since the previous
    /// call, so the first one returns `None`.
    pub fn usage(&mut self) -> Option<u8> {
        if self.0.is_none() {
            self.0 = open();
            // SAFETY: the query was just opened.
            unsafe { PdhCollectQueryData(self.0?.0) };
            return None;
        }
        let (query, counter) = self.0?;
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
            busiest(buffer.iter().take(count as usize).filter_map(|i| {
                Some((i.szName.to_string().ok()?, i.FmtValue.Anonymous.doubleValue))
            }))
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        if let Some((query, _)) = self.0 {
            // SAFETY: an open query, closed once.
            unsafe { PdhCloseQuery(query) };
        }
    }
}

fn open() -> Option<(PDH_HQUERY, PDH_HCOUNTER)> {
    let (mut query, mut counter) = (PDH_HQUERY::default(), PDH_HCOUNTER::default());
    let path = w!("\\GPU Engine(*engtype_3D)\\Utilization Percentage");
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
    Some((query, counter))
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

/// Degrees Celsius of the warmest card that reports it.
pub fn temperature() -> Option<u8> {
    let mut list = [D3DKMT_ADAPTERINFO::default(); 16];
    let mut adapters =
        D3DKMT_ENUMADAPTERS2 { NumAdapters: list.len() as u32, pAdapters: list.as_mut_ptr() };
    // SAFETY: the list holds as many entries as announced.
    if unsafe { D3DKMTEnumAdapters2(&mut adapters) }.is_err() {
        return None;
    }
    let mut warmest = 0;
    for adapter in list.iter().take(adapters.NumAdapters as usize) {
        let mut data = D3DKMT_ADAPTER_PERFDATA::default();
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: adapter.hAdapter,
            Type: KMTQAITYPE_ADAPTERPERFDATA,
            pPrivateDriverData: (&raw mut data).cast(),
            PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
        };
        // SAFETY: the buffer matches the asked type; each listed adapter was
        // opened by the enumeration and is closed here.
        unsafe {
            if D3DKMTQueryAdapterInfo(&mut query).is_ok() {
                // Tenths of a degree.
                warmest = warmest.max(data.Temperature / 10);
            }
            let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: adapter.hAdapter });
        }
    }
    u8::try_from(warmest).ok().filter(|t| *t > 0)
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
            let usage = gpu.usage();
            let middle = std::time::Instant::now();
            let heat = temperature();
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
