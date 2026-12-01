#![cfg(unix)]

use std::path::Path;

use gryt_helper::startup;

#[test]
fn the_startup_entry_is_written_and_removed_under_a_scratch_folder() {
    let dir = std::env::temp_dir().join(format!("gs{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    unsafe {
        std::env::set_var(startup::AGENTS_DIR_ENV, &dir);
        std::env::set_var("XDG_CONFIG_HOME", &dir);
    }
    assert!(!startup::is_registered());
    startup::register(Path::new("/opt/gryt/gryt-helper")).unwrap();
    assert!(startup::is_registered());
    let entry = if cfg!(target_os = "macos") { dir.join("chat.gryt.helper.plist") } else { dir.join("autostart/chat.gryt.helper.desktop") };
    assert!(std::fs::read_to_string(&entry).unwrap().contains("/opt/gryt/gryt-helper"));
    startup::unregister().unwrap();
    assert!(!startup::is_registered());
    startup::unregister().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
