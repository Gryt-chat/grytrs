fn path() -> Option<std::path::PathBuf> {
    let base = crate::local_store::config_base()?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("server-order.json"))
}

pub fn read() -> Vec<String> {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .unwrap_or_default()
}

pub fn write(hosts: &[String]) {
    if let (Some(p), Ok(text)) = (path(), serde_json::to_string(hosts)) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, text);
    }
}

pub const LIST: &str = "servers";
