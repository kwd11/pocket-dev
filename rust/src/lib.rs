#[cfg(target_os = "android")]
mod android;
pub mod bridge;
#[cfg(not(phone_command))]
pub mod control;
#[cfg(not(phone_command))]
pub mod fix;
#[cfg(not(phone_command))]
pub mod github;
pub mod render;
#[cfg(test)]
mod send;
pub mod session;
pub mod setup;
