//! Stands in for Rocket League, to develop and test without the game.
//!
//! The simulator listens on the same ports and speaks the same protocol, so the
//! core cannot tell the difference.

mod scenario;
mod world;

pub use scenario::{Action, BUILT_IN, InvalidScenario, Scenario, Step, View};
pub use world::{Output, World};
