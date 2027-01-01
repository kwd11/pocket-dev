#[cfg(target_os = "android")]
mod android;
pub mod bridge;
#[cfg(not(phone_command))]
pub mod control;
#[cfg(not(phone_command))]
pub mod fix;
#[cfg(not(phone_command))]
pub mod github;
// Built into the `phone` command; here only so `cargo test` runs its tests.
#[cfg(test)]
#[allow(dead_code)]
mod mcp;
pub mod render;
#[cfg(test)]
mod send;
pub mod session;
pub mod setup;
