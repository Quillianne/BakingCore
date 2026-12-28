//! The core of BakingCore: it follows Rocket League and shares what it learns.
//!
//! The core has no window and depends on no user interface.

pub mod model;
mod tracker;

pub use tracker::Tracker;
