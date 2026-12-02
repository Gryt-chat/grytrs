use gryt_core::session::Command;
use tokio::sync::mpsc::UnboundedSender;

pub fn detecting() -> bool {
    false
}

pub fn enabled() -> bool {
    false
}

pub fn recentre_once(_: UnboundedSender<Command>) {}

pub fn follow(_: UnboundedSender<Command>) {}

pub fn stop(_: &UnboundedSender<Command>) {}
