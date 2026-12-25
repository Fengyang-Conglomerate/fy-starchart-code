//! Offline geographic location parser and simplified vector world heatmap data (zero external geocoding API dependencies).

pub mod dict;
pub mod world_map;

use std::collections::BTreeMap;

use crate::model::CountryStat;

/// Offline-aggregates public user `location` strings into country/region counts sorted descending by count.
#[must_use]
pub fn aggregate_locations<'a, I>(locations: I) -> Vec<CountryStat>
where
    I: IntoIterator<Item = &'a str>,
{
    let mut counts: BTreeMap<&'static str, u64> = BTreeMap::new();
    for raw in locations {
        if let Some(code) = dict::resolve_iso2(raw) {
            *counts.entry(code).or_insert(0) += 1;
        }
    }
    let mut stats: Vec<CountryStat> = counts
        .into_iter()
        .map(|(code, count)| CountryStat {
            code: code.to_string(),
            count,
        })
        .collect();
    stats.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.code.cmp(&b.code)));
    stats
}
