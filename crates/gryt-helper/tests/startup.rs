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
    let entry = |label: &str| if cfg!(target_os = "macos") { dir.join(format!("{label}.plist")) } else { dir.join(format!("autostart/{label}.desktop")) };
    assert!(std::fs::read_to_string(entry("chat.gryt.rs.helper")).unwrap().contains("/opt/gryt/gryt-helper"));
    startup::unregister().unwrap();
    assert!(!startup::is_registered());
    startup::unregister().unwrap();

    std::fs::write(entry("chat.gryt.helper"), "written under the old label").unwrap();
    assert!(startup::is_registered(), "an entry from before the rename still counts as on");
    startup::register(Path::new("/opt/gryt/gryt-helper")).unwrap();
    assert!(!entry("chat.gryt.helper").exists() && entry("chat.gryt.rs.helper").exists());
    std::fs::write(entry("chat.gryt.helper"), "written under the old label").unwrap();
    startup::unregister().unwrap();
    assert!(!startup::is_registered());
    let _ = std::fs::remove_dir_all(&dir);
}
