//! ProjectR-Shield: multi-platform connection/routing bridge, Root CA and
//! diagnostics for PC, handhelds, Linux/Steam Deck, Apple Silicon, virtual
//! machines, Xbox Dev Mode, PS4/PS5, iOS and Android.
//!
//! Project R has no anti-cheat engine. This crate keeps the connection plan
//! tooling, LAN bridge, Root CA and preflight doctor.

pub mod doctor;
pub mod platform;
pub mod platform_bridge;

pub use platform::Platform;
pub use platform_bridge::{build_connection_plan, is_epic_host, ConnectionPlan};
