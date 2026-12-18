use crate::utils::fs::{ensure_dir, launcher_config_dir};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;
use uuid::Uuid;

// Standard Microsoft OAuth Client ID used by Minecraft launchers
pub const MS_CLIENT_ID: &str = "00000000402b5328";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountProfile {
    pub username: String,
    pub uuid: String,
    pub is_microsoft: bool,
    pub skin_url: Option<String>,
    // The Minecraft access token must survive a launcher restart, otherwise the
    // profile can never be reloaded (see `load_active_account`). The auth file is
    // written with 0600 permissions, and diagnostics use a separate sanitized
    // report, so the token is not exposed anywhere else.
    #[serde(default)]
    pub access_token: String,
    pub refresh_token: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeviceCodeResponse {
    pub user_code: String,
    pub device_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
    pub message: String,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
struct MinecraftProfileResponse {
    id: String,
    name: String,
    skins: Option<Vec<MinecraftSkin>>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
struct MinecraftSkin {
    id: String,
    state: String,
    url: String,
}

/// Vanilla offline UUID: MD5-based name UUID (version 3) over
/// `"OfflinePlayer:<name>"`, matching `UUID.nameUUIDFromBytes` in Java.
/// Using any other derivation gives the same player a different UUID (and
/// therefore different playerdata) than vanilla and other launchers.
fn offline_uuid(username: &str) -> Uuid {
    let mut bytes = md5_digest(format!("OfflinePlayer:{}", username).as_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x30; // version 3
    bytes[8] = (bytes[8] & 0x3f) | 0x80; // IETF variant
    Uuid::from_bytes(bytes)
}

/// Minimal MD5 implementation (RFC 1321), used only for offline UUIDs so no
/// extra dependency is needed.
fn md5_digest(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee,
    0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be,
    0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa,
    0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
    0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c,
    0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05,
    0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039,
    0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1,
    0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];

    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut message = input.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_le_bytes());

    for chunk in message.chunks_exact(64) {
        let mut words = [0u32; 16];
        for (i, word) in words.iter_mut().enumerate() {
            *word = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }

        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let sum = f
                .wrapping_add(a)
                .wrapping_add(K[i])
                .wrapping_add(words[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(sum.rotate_left(S[i]));
        }

        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut digest = [0u8; 16];
    digest[0..4].copy_from_slice(&a0.to_le_bytes());
    digest[4..8].copy_from_slice(&b0.to_le_bytes());
    digest[8..12].copy_from_slice(&c0.to_le_bytes());
    digest[12..16].copy_from_slice(&d0.to_le_bytes());
    digest
}

pub struct AuthManager {
    client: Client,
    auth_file: PathBuf,
}

impl AuthManager {
    pub fn new() -> Self {
        let auth_file = launcher_config_dir().join("auth.json");
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("NUX-Launcher-Linux/1.0.0 (Debian; Rust)")
            .build()
            .unwrap_or_default();

        Self { client, auth_file }
    }

    pub fn load_active_account(&self) -> Option<AccountProfile> {
        if self.auth_file.exists() {
            if let Ok(content) = fs::read_to_string(&self.auth_file) {
                match serde_json::from_str::<AccountProfile>(&content) {
                    Ok(profile) => {
                        // Profiles written by older builds have no persisted access
                        // token. They must not be used for an online launch, so the
                        // player is asked to sign in again instead.
                        if profile.is_microsoft && profile.access_token.trim().is_empty() {
                            log::warn!(
                                "Stored Microsoft profile for '{}' has no access token; re-authentication required",
                                profile.username
                            );
                            return None;
                        }
                        return Some(profile);
                    }
                    Err(e) => {
                        log::warn!("Failed to parse stored account profile: {}", e);
                    }
                }
            }
        }
        None
    }

    pub fn save_active_account(&self, profile: &AccountProfile) -> std::io::Result<()> {
        if let Some(p) = self.auth_file.parent() {
            ensure_dir(p)?;
        }
        let json = serde_json::to_string_pretty(profile)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(&self.auth_file, json)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.auth_file, fs::Permissions::from_mode(0o600));
        }

        Ok(())
    }

    pub fn logout(&self) -> std::io::Result<()> {
        if self.auth_file.exists() {
            fs::remove_file(&self.auth_file)?;
        }
        Ok(())
    }

    /// Sets up a local offline player profile
    pub fn create_offline_profile(&self, username: &str) -> AccountProfile {
        let clean_name = if username.trim().is_empty() {
            "Player".to_string()
        } else {
            username.trim().to_string()
        };

        let uuid = offline_uuid(&clean_name);

        AccountProfile {
            username: clean_name,
            uuid: uuid.simple().to_string(),
            is_microsoft: false,
            skin_url: None,
            access_token: "offline_token".to_string(),
            refresh_token: None,
        }
    }

    /// Sets up a designated Demo Mode profile with clearly labeled sample data
    pub fn create_demo_profile(&self) -> AccountProfile {
        AccountProfile {
            username: "Demo Explorer (Sample Data)".to_string(),
            uuid: "00000000-0000-0000-0000-000000000000".to_string(),
            is_microsoft: false,
            skin_url: None,
            access_token: "DEMO_SIMULATED_SESSION".to_string(),
            refresh_token: None,
        }
    }

    /// Step 1: Initiate Microsoft OAuth Device Code Flow
    pub async fn initiate_device_code(&self) -> Result<DeviceCodeResponse, String> {
        let params = [
            ("client_id", MS_CLIENT_ID),
            ("scope", "service::user.auth.xboxlive.com::MBI_SSL"),
        ];

        let resp = self
            .client
            .post("https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode")
            .form(&params)
            .send()
            .await
            .map_err(|e| format!("Failed to initiate device code login: {}", e))?;

        if !resp.status().is_success() {
            return Err(format!(
                "Device code request failed with status: {}",
                resp.status()
            ));
        }

        resp.json::<DeviceCodeResponse>()
            .await
            .map_err(|e| format!("Failed to parse device code response: {}", e))
    }

    /// Step 2: Poll for MSA Token
    pub async fn poll_device_code_token(
        &self,
        device_code: &str,
        interval_secs: u64,
        max_attempts: usize,
    ) -> Result<String, String> {
        let params = [
            ("client_id", MS_CLIENT_ID),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", device_code),
        ];

        let sleep_dur = Duration::from_secs(interval_secs.max(2));

        for _ in 0..max_attempts {
            tokio::time::sleep(sleep_dur).await;

            let resp = self
                .client
                .post("https://login.microsoftonline.com/consumers/oauth2/v2.0/token")
                .form(&params)
                .send()
                .await
                .map_err(|e| format!("Token poll failed: {}", e))?;

            if let Ok(token_resp) = resp.json::<TokenResponse>().await {
                if let Some(token) = token_resp.access_token {
                    return Ok(token);
                }
                if let Some(err) = token_resp.error {
                    if err != "authorization_pending" {
                        return Err(format!("Authorization error: {}", err));
                    }
                }
            }
        }

        Err("Device code authorization timed out".to_string())
    }

    /// Step 3: Complete Xbox Live -> XSTS -> Minecraft services authentication
    pub async fn complete_minecraft_login(
        &self,
        msa_token: &str,
    ) -> Result<AccountProfile, String> {
        // 1. Xbox Live authentication
        let xbl_body = serde_json::json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={}", msa_token)
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        });

        let xbl_resp = self
            .client
            .post("https://user.auth.xboxlive.com/user/authenticate")
            .json(&xbl_body)
            .send()
            .await
            .map_err(|e| format!("XBL auth failed: {}", e))?;

        if !xbl_resp.status().is_success() {
            return Err("Xbox Live authentication failed".to_string());
        }

        let xbl_json: serde_json::Value = xbl_resp.json().await.map_err(|e| e.to_string())?;
        let xbl_token = xbl_json["Token"].as_str().ok_or("Missing XBL Token")?;
        let user_hash = xbl_json["DisplayClaims"]["xui"][0]["uhs"]
            .as_str()
            .ok_or("Missing user hash")?;

        // 2. XSTS Token authentication
        let xsts_body = serde_json::json!({
            "Properties": {
                "SandboxId": "RETAIL",
                "UserTokens": [xbl_token]
            },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        });

        let xsts_resp = self
            .client
            .post("https://xsts.auth.xboxlive.com/xsts/authorize")
            .json(&xsts_body)
            .send()
            .await
            .map_err(|e| format!("XSTS auth failed: {}", e))?;

        if !xsts_resp.status().is_success() {
            return Err(
                "XSTS authentication failed. Account might not have Xbox profile.".to_string(),
            );
        }

        let xsts_json: serde_json::Value = xsts_resp.json().await.map_err(|e| e.to_string())?;
        let xsts_token = xsts_json["Token"].as_str().ok_or("Missing XSTS Token")?;

        // 3. Minecraft Service Login
        let mc_login_body = serde_json::json!({
            "identityToken": format!("XBL3.0 x={};{}", user_hash, xsts_token)
        });

        let mc_resp = self
            .client
            .post("https://api.minecraftservices.com/authentication/login_with_xbox")
            .json(&mc_login_body)
            .send()
            .await
            .map_err(|e| format!("Minecraft login endpoint failed: {}", e))?;

        if !mc_resp.status().is_success() {
            return Err("Failed to authenticate with Minecraft Services".to_string());
        }

        let mc_json: serde_json::Value = mc_resp.json().await.map_err(|e| e.to_string())?;
        let mc_token = mc_json["access_token"]
            .as_str()
            .ok_or("Missing Minecraft access token")?;

        // 4. Verify Minecraft Ownership / Entitlements
        let store_resp = self
            .client
            .get("https://api.minecraftservices.com/entitlements/mcstore")
            .bearer_auth(mc_token)
            .send()
            .await
            .map_err(|e| format!("Failed to verify game ownership: {}", e))?;

        if !store_resp.status().is_success() {
            return Err("Could not verify Minecraft game ownership.".to_string());
        }

        // 5. Fetch Profile
        let profile_resp = self
            .client
            .get("https://api.minecraftservices.com/minecraft/profile")
            .bearer_auth(mc_token)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch Minecraft profile: {}", e))?;

        if !profile_resp.status().is_success() {
            return Err(
                "Account does not own Minecraft Java Edition or has no profile created."
                    .to_string(),
            );
        }

        let profile_data: MinecraftProfileResponse =
            profile_resp.json().await.map_err(|e| e.to_string())?;
        let skin_url = profile_data
            .skins
            .and_then(|s| s.into_iter().find(|sk| sk.state == "ACTIVE"))
            .map(|s| s.url);

        let profile = AccountProfile {
            username: profile_data.name,
            uuid: profile_data.id,
            is_microsoft: true,
            skin_url,
            access_token: mc_token.to_string(),
            refresh_token: None,
        };

        let _ = self.save_active_account(&profile);
        Ok(profile)
    }
}
