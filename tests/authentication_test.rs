use ad_launcher::core::authentication::AccountProfile;

#[test]
fn test_account_profile_json_roundtrip_keeps_identity() {
    let profile = AccountProfile {
        username: "Steve".to_string(),
        uuid: "069a79f444e94726a5befca90e38aaf5".to_string(),
        is_microsoft: true,
        skin_url: Some("https://textures.minecraft.net/texture/abc".to_string()),
        access_token: "mc-access-token".to_string(),
        refresh_token: Some("msa-refresh-token".to_string()),
    };

    let json = serde_json::to_string(&profile).expect("profile should serialize");
    let restored: AccountProfile =
        serde_json::from_str(&json).expect("serialized profile should deserialize");

    assert_eq!(restored.username, profile.username);
    assert_eq!(restored.uuid, profile.uuid);
    assert_eq!(restored.is_microsoft, profile.is_microsoft);
    assert_eq!(restored.skin_url, profile.skin_url);
    assert_eq!(restored.access_token, profile.access_token);
    assert_eq!(restored.refresh_token, profile.refresh_token);
}

#[test]
fn test_legacy_profile_without_token_still_deserializes() {
    // Profiles saved by builds that skipped the access token must not make the
    // whole auth file unreadable.
    let legacy = r#"{
        "username": "Steve",
        "uuid": "069a79f444e94726a5befca90e38aaf5",
        "is_microsoft": true,
        "skin_url": null,
        "refresh_token": null
    }"#;

    let profile: AccountProfile =
        serde_json::from_str(legacy).expect("legacy profile should deserialize");
    assert_eq!(profile.username, "Steve");
    assert!(profile.access_token.is_empty());
}

#[test]
fn test_offline_profile_is_stable_for_same_username() {
    let manager = ad_launcher::core::authentication::AuthManager::new();
    let a = manager.create_offline_profile("Steve");
    let b = manager.create_offline_profile("Steve");
    let c = manager.create_offline_profile("Alex");

    assert_eq!(a.uuid, b.uuid);
    assert_ne!(a.uuid, c.uuid);
    assert_eq!(a.access_token, "offline_token");
}

#[test]
fn test_offline_uuid_matches_vanilla() {
    // Vanilla derives the offline UUID as MD5 nameUUIDFromBytes over
    // "OfflinePlayer:Steve"; any other derivation breaks playerdata
    // compatibility with vanilla/offline-mode servers.
    let manager = ad_launcher::core::authentication::AuthManager::new();
    let profile = manager.create_offline_profile("Steve");
    assert_eq!(profile.uuid, "5627dd98e6be3c21b8a8e92344183641");
}
