//! Zero-`unsafe` domain refinement types, finite floating-point SVG coordinates, and white-box predicates built on `fy-refine`.
//!
//! This module follows a systematic symmetric naming convention:
//! - Predicate type aliases end with `*Rule` and encode composable white-box static invariants;
//! - Owned refined carriers (`String`) and borrowed refined slices (`str` / `[T]`) are named
//!   `<Concept>` and `<Concept>Str`, respectively;
//! - Boundary parsers and boolean validators provide `parse_*` and `is_valid_*` families,
//!   mapping low-level type-level proof failures to user-friendly English errors;
//! - SVG geometric coordinates use [`SvgCoord`] ([`fy_refine::subset::float::RationalF64`]) and
//!   [`SvgPoint`], ruling out `NaN`, `±inf`, and `-0.0` at the type level.
//!
//! # Examples
//!
//! ```
//! use fy_starchart::refined::{
//!     SvgPoint, fmt_svg_coord, parse_country_code, parse_file_prefix, parse_hex_color,
//!     parse_org_name, parse_package_name, parse_repo_id, split_repo_id, svg_coord,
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
//!
//! let org = parse_org_name("Fengyang-Conglomerate").unwrap();
//! assert_eq!(org, "Fengyang-Conglomerate");
//!
//! let scoped = parse_package_name("@types/node").unwrap();
//! assert_eq!(scoped, "@types/node");
//!
//! let prefix = parse_file_prefix("star-chart").unwrap();
//! assert_eq!(prefix, "star-chart");
//!
//! let safe = SvgPoint::new(f64::NAN, -0.0);
//! assert_eq!(fmt_svg_coord(safe.x).to_string(), "0.0");
//! assert_eq!(fmt_svg_coord(svg_coord(-0.04)).to_string(), "0.0");
//! ```

use std::fmt;

use fy_refine::prelude::*;
use fy_refine::subset::float::RationalF64;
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

/// `serde` deserializer for optional [`HexColor`] fields with user-friendly error messages (zero extra clone on the success path).
pub(crate) fn deserialize_opt_hex_color<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<HexColor>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    raw.map(|s| {
        HexColor::try_from_val(s).map_err(|err| {
            serde::de::Error::custom(format!(
                "expected hex color like #f59e0b, got '{}'",
                err.as_inner()
            ))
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

/// `serde` deserializer for [`CountryCode`] with user-friendly error messages (zero extra clone on the success path).
pub(crate) fn deserialize_country_code<'de, D>(
    deserializer: D,
) -> std::result::Result<CountryCode, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = String::deserialize(deserializer)?;
    CountryCode::try_from_val(raw).map_err(|err| {
        serde::de::Error::custom(format!(
            "country code must be 2 ASCII uppercase letters (e.g. CN, US), got '{}'",
            err.as_inner()
        ))
    })
}

// ============================================================================
// 3. Shared safety sub-rule: disallow consecutive double dots `..`
// ============================================================================

/// Zero-allocation sliding-window white-box predicate disallowing `".."` to block path traversal segments.
pub type NoDoubleDotRule = then!(
    Bytes,
    IterWindows2,
    IterAll<Not<and_fork!(then!(Proj<0>, EqByte<b'.'>), then!(Proj<1>, EqByte<b'.'>))>>,
);

// ============================================================================
// 4. GitHub repository identifiers (`owner/repo`): RepoIdRule / RepoId / RepoIdStr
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

/// Trims surrounding whitespace and strictly parses a [`RepoId`] (rejecting leading, trailing, or duplicate `'/'`).
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] if `input` does not strictly match `owner/repo` or contains disallowed characters.
pub fn parse_repo_id(input: &str) -> Result<RepoId> {
    let cleaned = input.trim();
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
// 5. GitHub organization names: OrgNameRule / OrgName / OrgNameStr
// ============================================================================

/// White-box predicate for bytes allowed in a GitHub organization identifier: `[A-Za-z0-9_-]` (forbids `/`, `\`, `.`, `?`, `#`, and whitespace).
pub type OrgNameByteRule = or_fork!(IsAsciiAlphanumeric, EqByte<b'-'>, EqByte<b'_'>);

/// White-box predicate for a GitHub organization identifier: non-empty, `[A-Za-z0-9_-]` only, with no leading or trailing `'-'`.
pub type OrgNameRule = and_fork!(
    IsNonEmpty,
    AllBytes<OrgNameByteRule>,
    then!(FirstByte, IsSomeAnd<NeByte<b'-'>>),
    then!(LastByte, IsSomeAnd<NeByte<b'-'>>),
);

/// Statically verified GitHub organization name (safe to embed directly into API URL path segments).
pub type OrgName = Subset<OrgNameRule, String>;

/// Statically verified borrowed GitHub organization name slice.
pub type OrgNameStr = Subset<OrgNameRule, str>;

/// Returns `true` if `input` is a valid GitHub organization name.
#[must_use]
pub fn is_valid_org_name(input: &str) -> bool {
    OrgNameStr::try_from_ref(input).is_ok()
}

/// Trims surrounding whitespace and parses an [`OrgName`].
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] if the organization name is empty or contains disallowed path characters.
pub fn parse_org_name(input: &str) -> Result<OrgName> {
    let trimmed = input.trim();
    OrgName::try_from_val(trimmed.to_string()).map_err(|_| {
        Error::InvalidInput(format!(
            "organization name must contain only ASCII alphanumeric, '-' or '_' (no leading/trailing '-'), got '{input}'"
        ))
    })
}

// ============================================================================
// 6. Registry package names (crates.io / PyPI / npm including `@scope/pkg`): PackageName
// ============================================================================

/// White-box predicate for bytes allowed in a single package name segment: `[A-Za-z0-9._-]`.
pub type PackageSegmentByteRule = or_fork!(
    IsAsciiAlphanumeric,
    EqByte<b'-'>,
    EqByte<b'_'>,
    EqByte<b'.'>,
);

/// White-box predicate for an unscoped package segment: non-empty, starts with ASCII alphanumeric, `[A-Za-z0-9._-]` only, and contains no `".."`.
pub type PackageSegmentRule = and_fork!(
    IsNonEmpty,
    AllBytes<PackageSegmentByteRule>,
    then!(FirstByte, IsSomeAnd<IsAsciiAlphanumeric>),
    NoDoubleDotRule,
);

/// White-box predicate for an npm scoped package name: `@<scope>/<name>`, where both `<scope>` and `<name>` satisfy [`PackageSegmentRule`].
pub type ScopedPackageNameRule = then!(
    AsBytes,
    SplitFirst,
    IsSomeAnd<
        and_fork!(
            then!(Proj<0>, EqByte<b'@'>),
            then!(
                Proj<1>,
                SplitOnceByte<b'/'>,
                IsSomeAnd<
                    and_fork!(
                        then!(Proj<0>, PackageSegmentRule),
                        then!(Proj<1>, PackageSegmentRule),
                    ),
                >,
            ),
        ),
    >,
);

/// Unified white-box predicate for package names: accepts unscoped names (`crates.io` / `PyPI` / `npm`) or npm `@scope/pkg` scoped names.
pub type PackageNameRule = or_fork!(PackageSegmentRule, ScopedPackageNameRule);

/// Statically verified package name (safe for URL path construction, blocking path traversal and query injection).
pub type PackageName = Subset<PackageNameRule, String>;

/// Statically verified borrowed package name slice.
pub type PackageNameStr = Subset<PackageNameRule, str>;

/// Statically verified unscoped package name (suitable for `crates.io` and `PyPI`).
pub type UnscopedPackageName = Subset<PackageSegmentRule, String>;

/// Statically verified borrowed unscoped package name slice.
pub type UnscopedPackageNameStr = Subset<PackageSegmentRule, str>;

/// Returns `true` if `input` is a valid package name (including npm `@scope/pkg`).
#[must_use]
pub fn is_valid_package_name(input: &str) -> bool {
    PackageNameStr::try_from_ref(input).is_ok()
}

/// Trims surrounding whitespace and parses a [`PackageName`] (allowing npm `@scope/pkg`).
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] if `input` is not a valid package identifier.
pub fn parse_package_name(input: &str) -> Result<PackageName> {
    let trimmed = input.trim();
    PackageName::try_from_val(trimmed.to_string()).map_err(|_| {
        Error::InvalidInput(format!(
            "package name must be a valid identifier (or npm '@scope/pkg'), got '{input}'"
        ))
    })
}

/// Trims surrounding whitespace and parses an unscoped [`UnscopedPackageName`] (for `crates.io` and `PyPI`).
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] if `input` is empty, contains a scope slash, or contains disallowed path characters.
pub fn parse_unscoped_package_name(input: &str) -> Result<UnscopedPackageName> {
    let trimmed = input.trim();
    UnscopedPackageName::try_from_val(trimmed.to_string()).map_err(|_| {
        Error::InvalidInput(format!(
            "package name must be a valid unscoped identifier without path separators, got '{input}'"
        ))
    })
}

// ============================================================================
// 7. Output filename prefix: FilePrefixRule / FilePrefix / FilePrefixStr
// ============================================================================

/// White-box single-byte predicate for output filename prefixes: forbids `'/'`, `'\\'`, NUL (`0x00`), and all ASCII control characters.
pub type FilePrefixByteRule =
    and_fork!(NeByte<b'/'>, NeByte<b'\\'>, NeByte<0>, Not<IsAsciiControl>,);

/// White-box predicate for output filename prefixes: non-empty, trimmed, free of path separators and control characters, not starting with `'.'`, and free of `".."`.
pub type FilePrefixRule = and_fork!(
    IsNonEmpty,
    IsTrimmed,
    AllBytes<FilePrefixByteRule>,
    then!(FirstByte, IsSomeAnd<NeByte<b'.'>>),
    NoDoubleDotRule,
);

/// Statically verified safe output filename prefix (blocks directory traversal, empty stems, and hidden dotfiles).
pub type FilePrefix = Subset<FilePrefixRule, String>;

/// Statically verified borrowed safe output filename prefix slice.
pub type FilePrefixStr = Subset<FilePrefixRule, str>;

/// Returns `true` if `input` is a safe output filename prefix.
#[must_use]
pub fn is_valid_file_prefix(input: &str) -> bool {
    FilePrefixStr::try_from_ref(input).is_ok()
}

/// Trims surrounding whitespace and parses a [`FilePrefix`].
///
/// # Errors
///
/// Returns [`Error::InvalidInput`] if the prefix is empty, contains `'/'`/`'\\'`/NUL/control characters, starts with `'.'`, or contains `".."`.
pub fn parse_file_prefix(input: &str) -> Result<FilePrefix> {
    let trimmed = input.trim();
    FilePrefix::try_from_val(trimmed.to_string()).map_err(|_| {
        Error::InvalidInput(format!(
            "file_prefix must be a non-empty filename stem without '/', '\\', '..', leading '.', or control characters, got '{input}'"
        ))
    })
}

// ============================================================================
// 8. Non-empty trimmed names: TrimmedNameRule / TrimmedName
// ============================================================================

/// White-box predicate for a non-empty string with no leading or trailing whitespace (`O(1)` check).
pub type TrimmedNameRule = and_fork!(IsNonEmpty, IsTrimmed);

/// Statically verified non-empty, trimmed generic identifier name.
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
// 9. Non-empty time-series point slices: NonEmptyPoints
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

// ============================================================================
// 10. Finite double-precision SVG coordinates: SvgCoord (`RationalF64`) & SvgPoint
// ============================================================================

/// SVG coordinate scalar statically verified by `fy-refine` [`RationalF64`] to be a finite canonical double-precision float.
///
/// Preserves full `f64` precision while ruling out `NaN`, `±inf`, and `-0.0` at the type level.
pub type SvgCoord = RationalF64;

/// Attempts to construct an [`SvgCoord`] from a raw `f64`, normalizing `-0.0` to `+0.0` and returning `None` for `NaN` or `±inf`.
#[must_use]
pub fn try_svg_coord(raw: f64) -> Option<SvgCoord> {
    let normalized = if raw.to_bits() == (-0.0_f64).to_bits() {
        0.0_f64
    } else {
        raw
    };
    Subset::<IsRat, f64>::try_from_val(normalized)
        .ok()
        .map(Subset::<IsRat, f64>::promise_into_nest_first_inner)
}

/// Safely constructs an [`SvgCoord`] from a raw `f64`, normalizing `-0.0` to `+0.0` and falling back to `+0.0` for non-finite values (`NaN`, `±inf`).
///
/// Uses zero `unsafe`, zero `unwrap`/`panic!`, verifying via `fy-refine`'s [`IsRat`] predicate and lifting into nested [`RationalF64`].
#[must_use]
pub fn svg_coord(raw: f64) -> SvgCoord {
    // Finite non-`-0.0` values pass `IsRat` on the first iteration; `-0.0` / `NaN` / `±inf` fall back to `+0.0` and succeed on the next iteration.
    let mut candidate = raw;
    loop {
        if let Ok(rat) = Subset::<IsRat, f64>::try_from_val(candidate) {
            return rat.promise_into_nest_first_inner();
        }
        candidate = 0.0_f64;
    }
}

/// 2D SVG canvas point guarded by [`SvgCoord`] ([`RationalF64`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SvgPoint {
    /// Horizontal coordinate `x` (finite `f64`, never `NaN`, `±inf`, or `-0.0`).
    pub x: SvgCoord,
    /// Vertical coordinate `y` (finite `f64`, never `NaN`, `±inf`, or `-0.0`).
    pub y: SvgCoord,
}

impl SvgPoint {
    /// Safely constructs an [`SvgPoint`] from raw `f64` coordinates (normalizing `-0.0` and falling back to `0.0` for non-finite values).
    #[must_use]
    pub fn new(x: f64, y: f64) -> Self {
        Self {
            x: svg_coord(x),
            y: svg_coord(y),
        }
    }

    /// Returns the underlying `f64` `x` value.
    #[must_use]
    pub fn x_f64(self) -> f64 {
        *self.x.as_base()
    }

    /// Returns the underlying `f64` `y` value.
    #[must_use]
    pub fn y_f64(self) -> f64 {
        *self.y.as_base()
    }
}

/// Zero-allocation 1-decimal SVG coordinate formatter (guarantees `0.0` instead of `-0.0` when rounding to zero).
#[derive(Debug, Clone, Copy)]
pub struct SvgCoordFmt1(SvgCoord);

impl fmt::Display for SvgCoordFmt1 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let v = *self.0.as_base();
        let rounded_tenths = (v * 10.0).round();
        // Catch values in `(-0.05, 0.0)` that would format as `"-0.0"` under `{:.1}`
        let clean =
            if rounded_tenths.to_bits() == 0 || rounded_tenths.to_bits() == (-0.0_f64).to_bits() {
                svg_coord(0.0)
            } else {
                self.0
            };
        write!(f, "{:.1}", clean.as_base())
    }
}

/// Zero-allocation integer SVG coordinate formatter (guarantees `0` instead of `-0` when rounding to zero).
#[derive(Debug, Clone, Copy)]
pub struct SvgCoordFmt0(SvgCoord);

impl fmt::Display for SvgCoordFmt0 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let v = *self.0.as_base();
        let rounded = v.round();
        let clean = if rounded.to_bits() == 0 || rounded.to_bits() == (-0.0_f64).to_bits() {
            svg_coord(0.0)
        } else {
            self.0
        };
        write!(f, "{:.0}", clean.as_base())
    }
}

/// Returns a zero-allocation formatter printing [`SvgCoord`] to 1 decimal place (never emits `NaN`, `inf`, or `-0.0`).
#[must_use]
pub const fn fmt_svg_coord(coord: SvgCoord) -> SvgCoordFmt1 {
    SvgCoordFmt1(coord)
}

/// Returns a zero-allocation formatter printing [`SvgCoord`] rounded to an integer (never emits `NaN`, `inf`, or `-0`).
#[must_use]
pub const fn fmt_svg_coord_int(coord: SvgCoord) -> SvgCoordFmt0 {
    SvgCoordFmt0(coord)
}
