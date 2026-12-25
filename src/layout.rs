//! Deterministic layout and collision-avoidance algorithms: linear Nice Numbers axis scaling,
//! monospace text measurement and pill-badge geometry, three-tier `SemVer` release selection with
//! greedy NMS, and automatic milestone scaling with four-direction bounding-box avoidance.

pub mod milestone;
pub mod nice;
pub mod release;
pub mod text;
