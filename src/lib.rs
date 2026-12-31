//! Riva Desk: AnyDesk benzeri uzak masaüstü. Modül haritası README.md içinde.
#[cfg(target_os = "android")]
pub mod android;
pub mod clip;
pub mod crypto;
pub mod dil;
pub mod files;
pub mod flow;
pub mod frames;
pub mod host;
pub mod pace;
pub mod p2p;
pub mod proto;
pub mod relay;
pub mod report;
pub mod rtc;
pub mod sound;
pub mod update;
pub mod video;
pub mod viewer;

#[cfg(not(target_os = "android"))]
mod desktop {
    #[cfg(any(windows, test))]
    pub mod bridge;
    pub mod capture;
    pub mod config;
    pub mod gui;
    pub mod input;
    pub mod overlay;
    #[cfg(windows)]
    pub mod dxgi;
    pub mod platform;
    pub mod record;
    #[cfg(windows)]
    pub mod service;
    #[cfg(windows)]
    pub mod setup;
    #[cfg(target_os = "linux")]
    pub mod wayland;
    #[cfg(target_os = "linux")]
    pub mod x11;
}
#[cfg(not(target_os = "android"))]
pub use desktop::*;
/// `crypto` tarayıcıda da derlenir (web/); orada saat başkadır.
pub(crate) use tokio::time::timeout;
