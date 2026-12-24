//! Summarize render-thread intervals from a local skyline_view.py --profile capture.
//! Intervals nest (lod_plan is part of lod_update). Never sum across names.
use flate2::read::MultiGzDecoder;
use horizon_perf_format::v1::{Capture, Side};
use prost::Message;
use std::{
    collections::{BTreeMap, HashMap},
    io::Read,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("expected a flight .hzperf capture")?;
    let mut bytes = Vec::new();
    MultiGzDecoder::new(std::fs::File::open(path)?)
        .take(512 << 20)
        .read_to_end(&mut bytes)?;
    let c = Capture::decode(&*bytes)?;
    let client = Side::Client as i32;
    let mark = |name: &str| {
        c.marks
            .iter()
            .find(|m| m.side == client && m.name == name)
            .map(|m| (m.t * 1e6).round() as u64)
            .ok_or("missing flight mark")
    };
    let (out, back) = (mark("out")?, mark("back")?);
    if out >= back || !c.stop.iter().any(|s| s.side == client) {
        return Err("incomplete flight".into());
    }
    let names: HashMap<_, _> = c
        .strings
        .iter()
        .filter(|s| s.side == client)
        .map(|s| (s.id, s.text.as_str()))
        .collect();
    let mut totals = BTreeMap::new();
    for t in c.timeline {
        if t.side != client || names.get(&t.thread) != Some(&"main") {
            continue;
        }
        if t.name.len() != t.start_us.len() || t.name.len() != t.dur_us.len() {
            return Err("invalid timeline".into());
        }
        for (i, id) in t.name.iter().enumerate() {
            let time = t.start_us[i];
            if time < out {
                continue;
            }
            let name = *names.get(id).ok_or("missing span name")?;
            let leg = if time < back { 0 } else { 1 };
            totals
                .entry((leg, name))
                .or_insert_with(Vec::new)
                .push(t.dur_us[i]);
        }
    }
    if !(0..2).all(|leg| totals.contains_key(&(leg, "update_world"))) {
        return Err("expected two legs with client timelines".into());
    }
    println!("leg\tspan\tcalls\tsum_ms\tp50_ms\tp95_ms\tp99_ms\tmax_ms\tover30");
    for ((leg, name), mut times) in totals {
        times.sort_unstable();
        let rank = |p: usize| f64::from(times[(times.len() * p).div_ceil(100) - 1]) / 1000.;
        let total = times.iter().copied().map(u64::from).sum::<u64>() as f64 / 1000.;
        println!(
            "{}\t{name}\t{}\t{total:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{}",
            ["out", "back"][leg],
            times.len(),
            rank(50),
            rank(95),
            rank(99),
            rank(100),
            times.iter().filter(|&&t| t > 30000).count()
        );
    }
    Ok(())
}
