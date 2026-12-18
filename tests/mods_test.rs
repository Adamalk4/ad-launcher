use ad_launcher::core::mods::{ModInfo, ModManager};

#[test]
fn test_known_performance_mods_detection() {
    assert!(ModManager::is_known_performance_mod("sodium", "Sodium"));
    assert!(ModManager::is_known_performance_mod("iris", "Iris"));
    assert!(ModManager::is_known_performance_mod("lithium", "Lithium"));
    assert!(ModManager::is_known_performance_mod(
        "ferritecore",
        "FerriteCore"
    ));
    assert!(ModManager::is_known_performance_mod("indium", "Indium"));
    assert!(ModManager::is_known_performance_mod(
        "modernfix",
        "ModernFix"
    ));
    assert!(!ModManager::is_known_performance_mod(
        "appleskin",
        "AppleSkin"
    ));
}

fn mod_info(path: std::path::PathBuf, enabled: bool) -> ModInfo {
    ModInfo {
        file_name: path.file_name().unwrap().to_string_lossy().to_string(),
        path,
        id: "sodium".to_string(),
        name: "Sodium".to_string(),
        version: "0.5.8".to_string(),
        description: String::new(),
        authors: Vec::new(),
        enabled,
        is_performance_mod: true,
    }
}

#[test]
fn toggle_mod_refuses_to_overwrite_existing_copy() {
    let game_dir = std::env::temp_dir().join(format!(
        "ad-launcher-mods-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&game_dir);
    let mods_dir = game_dir.join("mods");
    std::fs::create_dir_all(&mods_dir).unwrap();

    let enabled_jar = mods_dir.join("sodium.jar");
    let disabled_jar = mods_dir.join("sodium.jar.disabled");
    std::fs::write(&enabled_jar, b"enabled").unwrap();
    std::fs::write(&disabled_jar, b"disabled").unwrap();

    let manager = ModManager::new(&game_dir);
    let result = manager.toggle_mod(&mod_info(enabled_jar.clone(), true));
    assert!(result.is_err());
    // Neither copy may be lost.
    assert_eq!(std::fs::read(&enabled_jar).unwrap(), b"enabled");
    assert_eq!(std::fs::read(&disabled_jar).unwrap(), b"disabled");

    // With no conflicting copy, toggling still works.
    std::fs::remove_file(&disabled_jar).unwrap();
    let new_path = manager
        .toggle_mod(&mod_info(enabled_jar.clone(), true))
        .unwrap();
    assert_eq!(new_path, disabled_jar);
    assert_eq!(std::fs::read(&disabled_jar).unwrap(), b"enabled");

    let _ = std::fs::remove_dir_all(&game_dir);
}
