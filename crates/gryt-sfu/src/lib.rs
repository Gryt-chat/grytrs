#[macro_use]
pub mod log;
pub mod cert;
pub mod config;
pub mod conn;
pub mod envfile;
pub mod http;
pub mod hub;
pub mod metrics;
pub mod readiness;
pub mod rooms;
pub mod seal;
pub mod signal;
pub mod token;
pub mod udp;
pub mod video;
pub mod virtual_voice;
pub mod wt;

pub const VERSION: &str = match option_env!("GRYT_SFU_VERSION") {
    Some(v) => v,
    None => "dev",
};
