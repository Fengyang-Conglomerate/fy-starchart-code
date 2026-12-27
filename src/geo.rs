//! Offline geographic location resolver and simplified vector world heatmap data module (zero external geocoding API dependencies).
//!
//! # Examples
//!
//! ```
//! use fy_starchart::geo::aggregate_locations;
//! use fy_starchart::geo::dict::resolve_country_code;
//!
//! assert_eq!(resolve_country_code("San Francisco, CA").map(|c| c.as_inner()), Some("US"));
//! assert_eq!(resolve_country_code("Indiana").map(|c| c.as_inner()), Some("US"));
//!
//! let stats = aggregate_locations(["Beijing, China", "上海", "Berlin, DE"]);
//! assert_eq!(stats[0].code, "CN");
//! assert_eq!(stats[0].count, 2);
//! ```

pub mod dict;
pub mod world_map;

use std::collections::BTreeMap;

use crate::model::CountryStat;
use crate::refined::CountryCodeStr;

/// Aggregates a collection of public user `location` strings offline into country/region counts sorted by descending count.
#[must_use]
pub fn aggregate_locations<'a, I>(locations: I) -> Vec<CountryStat>
where
    I: IntoIterator<Item = &'a str>,
{
    let mut counts: BTreeMap<&'static CountryCodeStr, u64> = BTreeMap::new();
    for raw in locations {
        if let Some(code) = dict::resolve_country_code(raw) {
            *counts.entry(code).or_insert(0) += 1;
        }
    }
    let mut stats: Vec<CountryStat> = counts
        .into_iter()
        .map(|(code, count)| CountryStat::new(code.to_owned(), count))
        .collect();
    stats.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.code.cmp(&b.code)));
    stats
}
