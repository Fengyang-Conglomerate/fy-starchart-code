//! Zero-`unsafe` domain refinement types and white-box predicates built on `fy-refine`.
//!
//! This module follows a systematic symmetric naming convention:
//! - Predicate type aliases end with `*Rule` and encode composable white-box static invariants;
//! - Owned refined carriers (`String`) and borrowed refined slices (`str` / `[T]`) are named
//!   `<Concept>` and `<Concept>Str`, respectively;
//! - Boundary parsers and boolean validators provide `parse_*` and `is_valid_*` families,
//!   mapping low-level type-level proof failures to user-friendly English errors.
//!
//! # Examples
//!
//! ```
//! use fy_starchart::refined::{
//!     parse_country_code, parse_hex_color, parse_repo_id, split_repo_id,
//! };
//!
//! let color = parse_hex_color("#f59e0b").unwrap();
//! assert_eq!(color, "#f59e0b");
//! assert!(parse_hex_color("red\" onload=\"x").is_err());
//!
//! let code = parse_country_code("cn").unwrap();
//! assert_eq!(code, "CN");
//!
//! let repo = parse_repo_id("Fengyang-Conglomerate/fy-starchart-code").unwrap();
//! assert_eq!(split_repo_id(repo.as_view()), ("Fengyang-Conglomerate", "fy-starchart-code"));
//! ```

use fy_refine::prelude::*;
use serde::{Deserialize, Deserializer};

use crate::error::{Error, Result};
use crate::model::DailyPoint;

// ============================================================================
// 1. Hexadecimal colors: HexColorRule / HexColor / HexColorStr
// ============================================================================

/// White-box predicate for hexadecimal colors: strictly matches `#RGB` (4 bytes) or `#RRGGBB` (7 bytes).
pub type HexColorRule = and_fork!(
    or_fork!(LenEq<4>, LenEq<7>),
    then!(
        AsBytes,
        SplitFirst,
        IsSomeAnd<
            and_fork!(
                then!(Proj<0>, EqByte<b'#'>),
                then!(Proj<1>, AllBytes<IsAsciiHexdigit>),
            ),
        >,
    ),
);

/// Statically verified hexadecimal color string (`#RGB` or `#RRGGBB`), preventing SVG/XML attribute injection.
pub type HexColor = Subset<HexColorRule, String>;

/// Statically verified borrowed hexadecimal color slice (`&HexColorStr`).
pub type HexColorStr = Subset<HexColorRule, str>;

/// Returns `true` if `input` is a valid `#RGB` or `#RRGGBB` hexadecimal color.
#[must_use]
pub fn is_valid_hex_color(input: &str) -> bool {
    HexColorStr::try_from_ref(input).is_ok()
}

/// Parses and constructs a [`HexColor`], returning a user-friendly English error on failure.
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] if `input` does not match `#RGB` or `#RRGGBB`.
pub fn parse_hex_color(input: &str) -> Result<HexColor> {
    parse_hex_color_for_field("color", input)
}

/// Parses a [`HexColor`] with a field context label for config and CLI error reporting.
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] if `input` does not match `#RGB` or `#RRGGBB`.
pub fn parse_hex_color_for_field(field: &str, input: &str) -> Result<HexColor> {
    HexColor::try_from_val(input.to_string()).map_err(|_| {
        Error::InvalidInput(format!(
            "{field} must be a hex color like #f59e0b, got '{input}'"
        ))
    })
}

/// `serde` deserializer for optional [`HexColor`] fields with user-friendly error messages.
pub(crate) fn deserialize_opt_hex_color<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<HexColor>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    raw.map(|s| {
        HexColor::try_from_val(s.clone()).map_err(|_| {
            serde::de::Error::custom(format!("expected hex color like #f59e0b, got '{s}'"))
        })
    })
    .transpose()
}

// ============================================================================
// 2. ISO 3166-1 alpha-2 country/region codes: CountryCodeRule / CountryCode
// ============================================================================

/// White-box predicate for 2-letter uppercase ASCII ISO 3166-1 alpha-2 country/region codes (e.g. `"CN"`, `"US"`).
pub type CountryCodeRule = and_fork!(LenEq<2>, AllBytes<IsAsciiUppercase>);

/// Statically verified 2-letter uppercase ASCII country/region code.
pub type CountryCode = Subset<CountryCodeRule, String>;

/// Statically verified borrowed 2-letter uppercase ASCII country/region code slice.
pub type CountryCodeStr = Subset<CountryCodeRule, str>;

/// Returns `true` if `input` is a valid 2-letter uppercase ASCII country/region code.
#[must_use]
pub fn is_valid_country_code(input: &str) -> bool {
    CountryCodeStr::try_from_ref(input).is_ok()
}

/// Parses and constructs a [`CountryCode`] (trims whitespace and normalizes to ASCII uppercase before validation).
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] if the trimmed, uppercased input is not two ASCII letters.
pub fn parse_country_code(input: &str) -> Result<CountryCode> {
    let normalized = input.trim().to_ascii_uppercase();
    CountryCode::try_from_val(normalized).map_err(|_| {
        Error::InvalidInput(format!(
            "country code must be 2 ASCII uppercase letters (ISO 3166-1 alpha-2), got '{input}'"
        ))
    })
}

/// `serde` deserializer for [`CountryCode`] with user-friendly error messages.
pub(crate) fn deserialize_country_code<'de, D>(
    deserializer: D,
) -> std::result::Result<CountryCode, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = String::deserialize(deserializer)?;
    CountryCode::try_from_val(raw.clone()).map_err(|_| {
        serde::de::Error::custom(format!(
            "country code must be 2 ASCII uppercase letters (e.g. CN, US), got '{raw}'"
        ))
    })
}

// ============================================================================
// 3. GitHub repository identifiers (`owner/repo`): RepoIdRule / RepoId / RepoIdStr
// ============================================================================

/// White-box predicate for bytes allowed in a single GitHub repository identifier segment: `[A-Za-z0-9._-]`.
pub type RepoSegmentByteRule = or_fork!(
    IsAsciiAlphanumeric,
    EqByte<b'-'>,
    EqByte<b'_'>,
    EqByte<b'.'>,
);

/// White-box predicate for a single GitHub repository identifier segment: non-empty, `[A-Za-z0-9._-]` only, and not solely `'.'` (blocking `.` / `..` path traversal).
pub type RepoSegmentRule = and_fork!(
    IsNonEmpty,
    AllBytes<RepoSegmentByteRule>,
    AnyByte<NeByte<b'.'>>,
);

/// White-box predicate for a GitHub `owner/repo` identifier: splits once on `'/'` into two segments, each satisfying [`RepoSegmentRule`] (implicitly forbidding multiple `'/'`).
pub type RepoIdRule = then!(
    SplitOnceByte<b'/'>,
    IsSomeAnd<
        and_fork!(
            then!(Proj<0>, RepoSegmentRule),
            then!(Proj<1>, RepoSegmentRule),
        ),
    >,
);

/// Statically verified GitHub repository identifier (`owner/repo`).
pub type RepoId = Subset<RepoIdRule, String>;

/// Statically verified borrowed GitHub repository identifier slice.
pub type RepoIdStr = Subset<RepoIdRule, str>;

/// Returns `true` if `input` is a valid `owner/repo` repository identifier.
#[must_use]
pub fn is_valid_repo_id(input: &str) -> bool {
    RepoIdStr::try_from_ref(input).is_ok()
}

/// Trims surrounding whitespace and leading/trailing slashes, then parses and constructs a [`RepoId`].
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] if `input` is not in valid `owner/repo` format or contains disallowed characters.
pub fn parse_repo_id(input: &str) -> Result<RepoId> {
    let cleaned = input.trim().trim_matches('/');
    RepoId::try_from_val(cleaned.to_string()).map_err(|_| {
        Error::InvalidInput(format!(
            "repository must be in 'owner/repo' format with valid path segments, got '{input}'"
        ))
    })
}

/// Safely splits a statically verified [`RepoIdStr`] into `(owner, repo)`.
#[must_use]
pub fn split_repo_id(repo: &RepoIdStr) -> (&str, &str) {
    let raw = repo.as_inner();
    raw.split_once('/').unwrap_or((raw, ""))
}

// ============================================================================
// 4. Non-empty trimmed names (organizations / packages): TrimmedNameRule / TrimmedName
// ============================================================================

/// White-box predicate for a non-empty string with no leading or trailing whitespace (`O(1)` check).
pub type TrimmedNameRule = and_fork!(IsNonEmpty, IsTrimmed);

/// Statically verified non-empty, trimmed identifier name (e.g. organization or package name).
pub type TrimmedName = Subset<TrimmedNameRule, String>;

/// Statically verified borrowed non-empty, trimmed identifier name slice.
pub type TrimmedNameStr = Subset<TrimmedNameRule, str>;

/// Trims leading/trailing whitespace and constructs a [`TrimmedName`].
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] if the trimmed string is empty.
pub fn parse_trimmed_name(field: &str, input: &str) -> Result<TrimmedName> {
    let trimmed = input.trim();
    TrimmedName::try_from_val(trimmed.to_string())
        .map_err(|_| Error::InvalidInput(format!("{field} cannot be empty")))
}

// ============================================================================
// 5. Non-empty time-series point slices: NonEmptyPoints
// ============================================================================

/// Statically verified non-empty slice of [`DailyPoint`]s, eliminating empty-slice out-of-bounds indexing during rendering and bounds computation.
pub type NonEmptyPoints = Subset<IsNonEmpty, [DailyPoint]>;

/// Returns the first sample point of [`NonEmptyPoints`] (statically guarded by `IsNonEmpty`, zero bounds panics).
#[must_use]
pub fn first_point(points: &NonEmptyPoints) -> DailyPoint {
    *points.first_inner()
}

/// Returns the last sample point of [`NonEmptyPoints`] (statically guarded by `IsNonEmpty`, zero bounds panics).
#[must_use]
pub fn last_point(points: &NonEmptyPoints) -> DailyPoint {
    *points.last_inner()
}
