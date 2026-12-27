//! Offline simplified vector world map polygons and geographic region aggregation module.
//!
//! Map outlines are original minimalist stylized vector polygons (compatible with `MIT OR Apache-2.0`),
//! grouped by macro-region to dynamically compute four-tier heat coloring and top-3 hotspot pulse coordinates from real stargazer country distributions.

use std::collections::BTreeMap;

use crate::model::CountryStat;

/// Geographic heat region identifier on the simplified world map.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MapRegion {
    /// North America (United States, Canada, Mexico, etc.).
    NorthAmerica,
    /// South America (Brazil, Argentina, Chile, Colombia, etc.).
    SouthAmerica,
    /// Greenland / Arctic reference region.
    Greenland,
    /// Continental Europe.
    Europe,
    /// United Kingdom and Ireland.
    UkIreland,
    /// Africa.
    Africa,
    /// Core Asia (China, India, South Korea, Asian Russia, Middle East, etc.).
    AsiaCore,
    /// Japanese archipelago.
    Japan,
    /// Southeast Asia (Singapore, Indonesia, Vietnam, Thailand, Malaysia, Philippines, etc.).
    SoutheastAsia,
    /// Oceania (Australia, New Zealand).
    Oceania,
}

/// Four-tier shading level for the heatmap.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HeatTier {
    /// Zero or very low share (base neutral fill).
    Base,
    /// Low-to-moderate heat.
    Mid,
    /// High heat.
    High,
    /// Peak heat region.
    Peak,
}

/// Geometry path and hotspot center for a single map region (in the `280x150` internal logical coordinate space).
#[derive(Debug, Clone, Copy)]
pub struct RegionShape {
    /// Region enum identifier.
    pub region: MapRegion,
    /// Simplified SVG `path` commands.
    pub path: &'static str,
    /// Stroke width (thinner strokes for small islands).
    pub stroke_width: f64,
    /// Hotspot radar pulse center `(cx, cy)`.
    pub hotspot: (f64, f64),
}

/// All offline simplified world map region shapes (coordinate space `0..280 x 0..150`).
pub const WORLD_SHAPES: &[RegionShape] = &[
    RegionShape {
        region: MapRegion::Greenland,
        path: "M 96 14 L 118 10 L 124 22 L 108 32 L 95 26 Z",
        stroke_width: 0.7,
        hotspot: (110.0, 21.0),
    },
    RegionShape {
        region: MapRegion::Africa,
        path: "M 132 58 L 164 56 L 182 72 L 178 96 L 164 124 L 152 126 L 144 102 L 132 82 L 128 68 Z",
        stroke_width: 0.8,
        hotspot: (156.0, 86.0),
    },
    RegionShape {
        region: MapRegion::SouthAmerica,
        path: "M 66 86 L 84 86 L 100 100 L 94 122 L 80 140 L 72 136 L 68 114 L 62 98 Z",
        stroke_width: 0.8,
        hotspot: (82.0, 108.0),
    },
    RegionShape {
        region: MapRegion::SoutheastAsia,
        path: "M 232 88 L 252 88 L 258 96 L 236 96 Z",
        stroke_width: 0.6,
        hotspot: (244.0, 92.0),
    },
    RegionShape {
        region: MapRegion::Oceania,
        path: "M 238 106 L 268 104 L 278 120 L 266 134 L 242 132 L 234 118 Z",
        stroke_width: 0.8,
        hotspot: (256.0, 118.0),
    },
    RegionShape {
        region: MapRegion::NorthAmerica,
        path: "M 16 26 L 44 20 L 76 24 L 94 38 L 88 56 L 74 68 L 62 72 L 54 84 L 46 80 L 42 66 L 26 52 L 14 40 Z",
        stroke_width: 0.8,
        hotspot: (66.0, 50.0),
    },
    RegionShape {
        region: MapRegion::Europe,
        path: "M 134 26 L 158 20 L 176 28 L 174 44 L 158 52 L 140 52 L 130 44 Z",
        stroke_width: 0.8,
        hotspot: (152.0, 40.0),
    },
    RegionShape {
        region: MapRegion::UkIreland,
        path: "M 126 36 L 132 34 L 133 43 L 126 44 Z",
        stroke_width: 0.6,
        hotspot: (129.5, 39.0),
    },
    RegionShape {
        region: MapRegion::Japan,
        path: "M 262 50 L 268 48 L 270 58 L 262 62 Z",
        stroke_width: 0.6,
        hotspot: (266.0, 55.0),
    },
    RegionShape {
        region: MapRegion::AsiaCore,
        path: "M 176 24 L 222 18 L 266 26 L 274 44 L 258 62 L 246 76 L 228 82 L 214 74 L 200 84 L 188 74 L 180 58 L 172 46 Z",
        stroke_width: 0.8,
        hotspot: (242.0, 58.0),
    },
];

/// Maps an ISO 3166-1 alpha-2 code to its simplified world map region, returning `None` for unmapped codes.
#[must_use]
pub fn country_to_region(iso2: &str) -> Option<MapRegion> {
    match iso2 {
        "US" | "CA" | "MX" => Some(MapRegion::NorthAmerica),
        "BR" | "AR" | "CL" | "CO" | "PE" | "UY" | "VE" | "EC" | "CR" | "PA" | "DO" | "CU"
        | "GT" | "BO" | "PY" | "PR" => Some(MapRegion::SouthAmerica),
        "GL" => Some(MapRegion::Greenland),
        "GB" | "IE" => Some(MapRegion::UkIreland),
        "DE" | "FR" | "NL" | "CH" | "SE" | "NO" | "FI" | "DK" | "PL" | "ES" | "IT" | "PT"
        | "BE" | "AT" | "CZ" | "UA" | "RO" | "HU" | "GR" | "BG" | "SK" | "SI" | "HR" | "RS"
        | "EE" | "LV" | "LT" | "IS" | "LU" | "BY" => Some(MapRegion::Europe),
        "ZA" | "EG" | "NG" | "KE" | "MA" | "TN" | "DZ" | "GH" | "ET" => Some(MapRegion::Africa),
        "JP" => Some(MapRegion::Japan),
        "SG" | "ID" | "VN" | "TH" | "MY" | "PH" | "KH" | "MM" | "LA" | "BN" => {
            Some(MapRegion::SoutheastAsia)
        }
        "AU" | "NZ" => Some(MapRegion::Oceania),
        "CN" | "HK" | "TW" | "MO" | "KR" | "KP" | "IN" | "RU" | "IL" | "TR" | "AE" | "SA"
        | "PK" | "BD" | "LK" | "NP" | "KZ" | "UZ" | "MN" | "IR" | "IQ" | "JO" | "LB" | "QA"
        | "KW" | "OM" | "BH" | "AM" | "GE" | "AZ" => Some(MapRegion::AsiaCore),
        _ => None,
    }
}

/// Anchor point for a hotspot radar pulse.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RegionHotspot {
    /// Target geographic region.
    pub region: MapRegion,
    /// Logical center X coordinate.
    pub cx: f64,
    /// Logical center Y coordinate.
    pub cy: f64,
}

/// Computed region heat distribution and top-3 hotspots for the world map.
#[derive(Debug, Clone, PartialEq)]
pub struct RegionHeat {
    /// Four-tier heat level per region.
    pub tiers: BTreeMap<MapRegion, HeatTier>,
    /// Top-3 hotspot centers sorted by descending count.
    pub hotspots: Vec<RegionHotspot>,
}

/// Computes per-region heat tiers and top-3 hotspot centers from organization stargazer country statistics.
#[must_use]
pub fn compute_region_heat(countries: &[CountryStat]) -> RegionHeat {
    let mut region_counts: BTreeMap<MapRegion, u64> = BTreeMap::new();
    for stat in countries {
        if stat.count > 0
            && let Some(region) = country_to_region(stat.code.as_inner())
        {
            *region_counts.entry(region).or_insert(0) += stat.count;
        }
    }

    let max_count = region_counts.values().copied().max().unwrap_or(0);
    let mut tiers = BTreeMap::new();
    for shape in WORLD_SHAPES {
        let count = region_counts.get(&shape.region).copied().unwrap_or(0);
        let tier = if max_count == 0 || count == 0 {
            HeatTier::Base
        } else {
            let ratio = (count as f64) / (max_count as f64);
            if ratio >= 0.80 {
                HeatTier::Peak
            } else if ratio >= 0.30 {
                HeatTier::High
            } else if ratio >= 0.08 {
                HeatTier::Mid
            } else {
                HeatTier::Base
            }
        };
        tiers.insert(shape.region, tier);
    }

    let mut ranked: Vec<(MapRegion, u64)> =
        region_counts.into_iter().filter(|&(_, c)| c > 0).collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let hotspots = ranked
        .into_iter()
        .take(3)
        .filter_map(|(region, _)| {
            WORLD_SHAPES
                .iter()
                .find(|s| s.region == region)
                .map(|s| RegionHotspot {
                    region,
                    cx: s.hotspot.0,
                    cy: s.hotspot.1,
                })
        })
        .collect();

    RegionHeat { tiers, hotspots }
}
