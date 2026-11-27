use gryt_plugin::{log, moderation, on};
fn activate() -> Result<(), String> {
    let id = gryt_plugin::id();
    match id.as_str() {
        "hello" => {
            log::info(&format!("hello from {id} with {}", gryt_plugin::capabilities().join(",")));
            on("member:left", |p| { log::info(&format!("left {} {}", p["nickname"], p["reason"])); Ok(()) });
        }
        "badcap" => on("message:created", |_| Ok(())),
        "noevent" => on("message:deleted", |_| Ok(())),
        "throws" => return Err("activate broke".into()),
        "mod" => {
            on("message:created", |p| {
                let (user, ch, msg) = (p["userId"].as_str().unwrap_or(""), p["channelId"].as_str().unwrap_or(""), p["messageId"].as_str().unwrap_or(""));
                let text = p["text"].as_str().unwrap_or("");
                let said = |r: Result<(), String>| log::info(&format!("{text}: {}", r.err().unwrap_or("ok".into())));
                match text {
                    "kick me" => said(moderation::kick(user, Some("asked"))),
                    "ban me" => said(moderation::ban(user, Some(&"r".repeat(600)), Some(60_000.0))),
                    "delete this" => said(moderation::delete_message(ch, msg)),
                    "kick nobody" => said(moderation::kick("nope", None)),
                    "kick blank" => said(moderation::kick("  ", None)),
                    "delete dm" => said(moderation::delete_message("nochannel", msg)),
                    "delete blank" => said(moderation::delete_message(ch, " ")),
                    "delete twice" => {
                        said(moderation::delete_message(ch, msg));
                        said(moderation::delete_message(ch, msg));
                    }
                    _ => {}
                }
                Ok(())
            });
            on("member:left", |p| {
                let r = moderation::kick(p["userId"].as_str().unwrap_or(""), None);
                log::info(&format!("kick after {}: {}", p["reason"], r.err().unwrap_or("ok".into())));
                Ok(())
            });
        }
        "msg" => {
            gryt_plugin::messaging::on("echo", |m| {
                gryt_plugin::messaging::send("echo", &gryt_plugin::json!({ "got": m.data, "from": m.nickname }), Some(&[m.user_id.as_str()]));
                if m.data == "bad sends" {
                    let a = gryt_plugin::messaging::send("bad topic!", &gryt_plugin::json!(1), None);
                    let b = gryt_plugin::messaging::send("big", &gryt_plugin::json!("x".repeat(9000)), None);
                    let c = gryt_plugin::messaging::send("deep", &gryt_plugin::json!([[[[[[[[[1]]]]]]]]]), None);
                    log::info(&format!("bad sends {a} {b} {c}"));
                }
                Ok(())
            });
        }
        "flaky" => {
            on("message:created", |_| Err("broke on message".into()));
            gryt_plugin::messaging::on("echo", |_| panic!("broke on echo"));
        }
        "watcher" => {
            for e in ["message:created", "member:joined", "member:left"] {
                on(e, move |p| {
                    log::info(&describe(e, &p));
                    Ok(())
                });
            }
        }
        _ => {}
    }
    Ok(())
}
fn describe(e: &str, p: &gryt_plugin::Value) -> String {
    let keys: Vec<&str> = p.as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default();
    let at = p["at"].as_str().unwrap_or("");
    let at_ok = at.len() == 24 && at.as_bytes()[10] == b'T' && at.ends_with('Z');
    let detail = match e {
        "message:created" => format!("{} {}", p["text"], p["attachmentCount"]),
        "member:joined" => format!("{} {}", p["nickname"], p["inviteCode"]),
        _ => format!("{} {}", p["nickname"], p["reason"]),
    };
    format!("saw {e} {} {detail} at={at_ok}", keys.join(","))
}
gryt_plugin::export!(activate);
