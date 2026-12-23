//! ProjectR-Shield: cross-platform server-side anti-cheat engine and the
//! multi-platform connection/routing bridge (PC, handhelds, Linux/Steam Deck,
//! Apple Silicon through CrossOver/GPTK, Xbox Dev Mode, PS4/PS5).

pub mod anticheat;
pub mod doctor;
pub mod platform_bridge;

pub use anticheat::*;
pub use platform_bridge::{build_connection_plan, is_epic_host, ConnectionPlan};
