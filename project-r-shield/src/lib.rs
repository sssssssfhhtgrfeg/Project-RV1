//! ProjectR-Shield: cross-platform server-side anti-cheat engine and the
//! multi-platform connection/routing bridge, Root CA and diagnostics for PC,
//! handhelds, Linux/Steam Deck, Apple Silicon, virtual machines, Xbox Dev
//! Mode, PS4/PS5, iOS and Android.
//!
//! The anti-cheat engine checks cheat signals only. It never blocks a
//! platform, OS, hardware type, virtual machine or translation layer.

pub mod anticheat;
pub mod doctor;
pub mod platform;
pub mod platform_bridge;

pub use anticheat::*;
pub use platform::Platform;
pub use platform_bridge::{build_connection_plan, is_epic_host, ConnectionPlan};
