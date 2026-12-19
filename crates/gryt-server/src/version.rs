use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const CACHE_TTL: Duration = Duration::from_secs(5 * 60);
const STAGES: [&str; 3] = ["alpha", "beta", "rc"];

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Versions {
    stable: String,
    beta: Option<String>,
}

static CACHE: Mutex<Option<HashMap<&'static str, (Versions, Instant)>>> = Mutex::new(None);

type Parsed = ([u64; 3], Option<(usize, u64)>);

fn parse(v: &str) -> Option<Parsed> {
    let v = crate::js::trim(v);
    let (main, pre) = match v.split_once('-') {
        Some((m, p)) => (m, Some(p)),
        None => (v, None),
    };
    let nums: Vec<&str> = main.split('.').collect();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if nums.len() != 3 || !nums.iter().all(|n| digits(n)) {
        return None;
    }
    let release = [nums[0].parse().ok()?, nums[1].parse().ok()?, nums[2].parse().ok()?];
    let Some(pre) = pre else { return Some((release, None)) };
    let (stage, n) = pre.split_once('.')?;
    if stage.is_empty() || !stage.bytes().all(|b| b.is_ascii_lowercase()) || !digits(n) {
        return None;
    }
    let stage = STAGES.iter().position(|s| *s == stage)?;
    Some((release, Some((stage, n.parse().ok()?))))
}

fn compare(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    let ((ra, pa), (rb, pb)) = (parse(a)?, parse(b)?);
    Some(ra.cmp(&rb).then(match (pa, pb) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(_), None) => std::cmp::Ordering::Less,
        (Some(x), Some(y)) => x.cmp(&y),
    }))
}

fn channel(current: &str, stable: &str, beta: Option<&str>) -> &'static str {
    if current == stable {
        return "stable";
    }
    match compare(current, stable) {
        Some(o) if o.is_gt() && beta.is_some() => "beta",
        _ => "stable",
    }
}

fn component(current: &str, v: &Versions) -> Value {
    let ch = channel(current, &v.stable, v.beta.as_deref());
    let latest = if ch == "beta" { v.beta.clone().unwrap_or(v.stable.clone()) } else { v.stable.clone() };
    let update = compare(&latest, current).is_some_and(|o| o.is_gt());
    json!({ "current": current, "latest": latest, "latestStable": v.stable, "latestBeta": v.beta, "updateAvailable": update, "channel": ch })
}

fn reported(current: Option<&str>, v: &Versions) -> Value {
    match current {
        Some(c) => component(c, v),
        None => json!({ "current": null, "latest": v.stable, "latestStable": v.stable, "latestBeta": v.beta, "updateAvailable": false, "channel": "stable" }),
    }
}

fn newest(tags: &[String]) -> Versions {
    let pick = |pre: bool| tags.iter().filter(|t| parse(t).is_some_and(|(_, p)| p.is_some() == pre)).max_by(|a, b| compare(a, b).unwrap_or(std::cmp::Ordering::Equal)).cloned();
    Versions { stable: pick(false).unwrap_or("0.0.0".into()), beta: pick(true) }
}

// The *-rs images have no GitHub releases of their own, so read their tags on GHCR.
async fn tags(image: &str) -> Result<Vec<String>, String> {
    let agent = ("user-agent", "gryt-server");
    let r = crate::fetch::get(&format!("https://ghcr.io/token?scope=repository:gryt-chat/{image}:pull"), &[agent], Duration::from_secs(10)).await?;
    let token = serde_json::from_str::<Value>(&r.body).ok().and_then(|v| v["token"].as_str().map(String::from)).ok_or(format!("GHCR token {}", r.status))?;
    let auth = format!("Bearer {token}");
    let r = crate::fetch::get(&format!("https://ghcr.io/v2/gryt-chat/{image}/tags/list?n=1000"), &[agent, ("authorization", &auth)], Duration::from_secs(10)).await?;
    if !r.ok() {
        return Err(format!("GHCR {}", r.status));
    }
    let list = serde_json::from_str::<Value>(&r.body).map_err(|e| e.to_string())?;
    Ok(list["tags"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect()).unwrap_or_default())
}

async fn latest(image: &'static str) -> Versions {
    if let Some((v, at)) = CACHE.lock().unwrap().as_ref().and_then(|c| c.get(image)).cloned()
        && at.elapsed() < CACHE_TTL
    {
        return v;
    }
    let v = match tags(image).await {
        Ok(t) => newest(&t),
        Err(e) => {
            eprintln!("Version check: failed to read the tags of {image}: {e}");
            return Versions { stable: "0.0.0".into(), beta: None };
        }
    };
    CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(image, (v.clone(), Instant::now()));
    v
}

async fn answered(url: &str) -> Option<String> {
    let r = crate::fetch::get(url, &[], Duration::from_secs(5)).await.ok().filter(|r| r.ok())?;
    serde_json::from_str::<Value>(&r.body).ok()?["version"].as_str().map(String::from)
}

pub(crate) async fn status() -> Value {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let server_version = env("SERVER_VERSION").unwrap_or(crate::config::PORTED_FROM.into());
    let sfu_host = env("SFU_WS_HOST");
    let sfu_health = env("SFU_HEALTH_URL").or_else(|| {
        sfu_host.as_ref().map(|h| format!("{}/health", h.replacen("wss://", "https://", 1).replacen("ws://", "http://", 1)))
    });
    let worker_url = env("IMAGE_WORKER_URL").map(|u| format!("{}/version", u.strip_suffix('/').unwrap_or(&u)));
    let (server, sfu_versions, sfu_current, worker_current) = tokio::join!(
        latest("server-rs"),
        async {
            match &sfu_host {
                Some(_) => Some(latest("sfu-rs").await),
                None => None,
            }
        },
        async {
            match (&sfu_host, &sfu_health) {
                (Some(_), Some(h)) => answered(h).await,
                _ => None,
            }
        },
        async {
            match &worker_url {
                Some(u) => answered(u).await.filter(|v| v != "unknown"),
                None => None,
            }
        },
    );
    let worker = match &worker_current {
        Some(c) => reported(Some(c), &latest("image-worker-rs").await),
        None => Value::Null,
    };
    json!({
        "server": component(&server_version, &server),
        "sfu": sfu_versions.map_or(Value::Null, |v| reported(sfu_current.as_deref(), &v)),
        "worker": worker,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering::*;

    #[test]
    fn versions_compare_as_ts_does() {
        assert_eq!(parse("1.6.12"), Some(([1, 6, 12], None)));
        assert_eq!(parse("1.6.15-beta.1"), Some(([1, 6, 15], Some((1, 1)))));
        for bad in ["v1.6.12", "1.0.48-1-gafa06e4", "1.6.15-nightly.1", "1.6.15-beta"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(compare("1.6.15", "1.6.12"), Some(Greater));
        assert_eq!(compare("1.6.12", "1.7.0"), Some(Less));
        assert_eq!(compare("1.6.15-beta.1", "1.6.15"), Some(Less));
        assert_eq!(compare("1.6.15-beta.1", "1.6.14"), Some(Greater));
        assert_eq!(compare("1.6.15-beta.2", "1.6.15-beta.1"), Some(Greater));
        assert_eq!(compare("1.6.15-alpha.9", "1.6.15-beta.1"), Some(Less));
        assert_eq!(compare("1.6.15-rc.1", "1.6.15-beta.9"), Some(Greater));
        assert_eq!(compare("1.6.15-beta.1", "1.6.15-beta.1"), Some(Equal));
        assert_eq!(compare("1.0.48-1-gafa06e4", "1.0.49"), None);

        let (stable, beta) = ("1.6.12", "1.6.15-beta.1");
        assert_eq!(channel(beta, stable, Some(beta)), "beta");
        let v = |s: &str, b: Option<&str>| Versions { stable: s.into(), beta: b.map(String::from) };
        let info = component(beta, &v(stable, Some(beta)));
        assert_eq!((info["channel"].as_str(), info["latest"].as_str(), info["updateAvailable"].as_bool()), (Some("beta"), Some(beta), Some(false)));
        let info = component(beta, &v(stable, Some("1.6.16-beta.1")));
        assert_eq!((info["latest"].as_str(), info["updateAvailable"].as_bool()), (Some("1.6.16-beta.1"), Some(true)));
        let tags: Vec<String> = ["1", "1.0", "latest", "latest-beta", "1.0.2", "1.0.10", "1.0.9", "1.1.0-beta.1", "1.1.0-beta.2", "sha256-abc"].map(String::from).into();
        assert_eq!(newest(&tags), v("1.0.10", Some("1.1.0-beta.2")));
        assert_eq!(newest(&["latest".into()]), v("0.0.0", None));
        let info = component(beta, &v("1.6.15", Some(beta)));
        assert_eq!((info["channel"].as_str(), info["latest"].as_str(), info["updateAvailable"].as_bool()), (Some("stable"), Some("1.6.15"), Some(true)));
    }
}
