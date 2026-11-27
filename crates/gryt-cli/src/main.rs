mod config;
mod create;
mod docker;
mod doctor;
mod env;
mod http;
#[cfg_attr(not(test), allow(dead_code))]
mod lip;
mod pull;
mod remove;
mod start;
#[cfg_attr(not(test), allow(dead_code))] // gryt with no arguments runs it from the next PR
mod tui;
#[cfg_attr(not(test), allow(dead_code))]
mod tui_view;
mod update;
mod updater;

use config::{CHANNEL_BETA, CHANNEL_STABLE, Store};

const VERSION: &str = match option_env!("GRYT_VERSION") {
    Some(v) => v,
    None => "dev",
};

fn main() {
    let root = config::default_root().unwrap_or_else(|e| fatal(e));
    let store = Store { root };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first() else { fatal("the interactive manager isn't in the Rust port yet; use the Go gryt for it") };
    match command.as_str() {
        "version" | "--version" | "-v" => println!("gryt {VERSION}"),
        "help" | "--help" | "-h" => println!("{}", include_str!("help.txt").trim()),
        "channel" => std::process::exit(run_channel(&store, &args[1..])),
        "list" => list(&store),
        "env" => {
            if args.len() != 2 {
                fatal("usage: gryt env <server-id>");
            }
            show_env(&store, &args[1]);
        }
        "create" => std::process::exit(create::run_cli(&store, &args[1..])),
        "start" => std::process::exit(start::run_cli(&store, &args[1..])),
        "doctor" => std::process::exit(doctor::run(&store)),
        "remove" | "rm" => std::process::exit(remove::run_cli(&store, &args[1..])),
        "pull" => std::process::exit(pull::run_cli(&store, &args[1..])),
        "update" => std::process::exit(update::run_cli(VERSION, &args[1..])),
        other => fatal(format!("unknown command {}; run gryt help", config::go_quote(other))),
    }
}

fn run_channel(store: &Store, args: &[String]) -> i32 {
    let Some(channel) = args.first() else {
        println!("{}", store.preferences().channel);
        return 0;
    };
    if channel != CHANNEL_STABLE && channel != CHANNEL_BETA {
        eprintln!("gryt: channel must be {CHANNEL_STABLE} or {CHANNEL_BETA}");
        return 1;
    }
    if let Err(e) = store.set_channel(channel) {
        fatal(e);
    }
    let prefs = store.preferences();
    println!("Channel is now {}.", prefs.channel);
    println!("gryt update follows it, and servers you start run ghcr.io/gryt-chat/*:{}.", prefs.image_tag());
    println!("Servers already here keep their image until you run gryt pull <server>.");
    0
}

fn list(store: &Store) {
    let profiles = store.list().unwrap_or_else(|e| fatal(e));
    if profiles.is_empty() {
        println!("No Gryt servers configured. Run gryt to create one.");
        return;
    }
    for p in profiles {
        println!("{:<24} {:<22} {}", p.id, p.address(), p.name);
    }
}

fn show_env(store: &Store, id: &str) {
    let profiles = store.list().unwrap_or_else(|e| fatal(e));
    let Some(profile) = profiles.iter().find(|p| p.id == config::slug(id)) else {
        fatal(format!("server {} not found", config::go_quote(id)));
    };
    for s in store.settings(profile).unwrap_or_else(|e| fatal(e)) {
        let value = if s.sensitive { "••••••••" } else { s.value.as_str() };
        println!("{:<32} {:<10} {}", s.key, if s.live { "live" } else { "restart" }, value);
    }
}

pub(crate) fn fatal(err: impl std::fmt::Display) -> ! {
    eprintln!("gryt: {err}");
    std::process::exit(1)
}
