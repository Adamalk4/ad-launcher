use ad_launcher::config::settings::LauncherSettings;
use std::path::PathBuf;

fn temp_settings_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ad-launcher-settings-test-{}-{}",
        std::process::id(),
        name
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("settings.json")
}

#[test]
fn partial_settings_file_keeps_provided_values() {
    let path = temp_settings_path("partial");
    std::fs::write(&path, r#"{"ram_mb": 4096, "selected_instance": "inst-1"}"#).unwrap();

    let settings = LauncherSettings::load_from_path(&path);
    assert_eq!(settings.ram_mb, 4096);
    assert_eq!(settings.selected_instance, "inst-1");
    // Missing fields fall back to defaults instead of discarding the file.
    assert_eq!(
        settings.window_width,
        LauncherSettings::default().window_width
    );

    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn corrupt_settings_file_is_backed_up_not_overwritten() {
    let path = temp_settings_path("corrupt");
    std::fs::write(&path, "{ this is not json").unwrap();

    let settings = LauncherSettings::load_from_path(&path);
    assert_eq!(settings.ram_mb, LauncherSettings::default().ram_mb);

    let backup = path.with_file_name("settings.json.bak");
    assert_eq!(
        std::fs::read_to_string(&backup).unwrap(),
        "{ this is not json"
    );

    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}
