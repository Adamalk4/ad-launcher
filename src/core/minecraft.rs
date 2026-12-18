use crate::config::settings::LauncherSettings;
use crate::core::authentication::AccountProfile;
use crate::core::instances::Instance;
use crate::core::java::{discover_java_runtimes, JavaRuntime};
use crate::core::manifest::VersionPackage;
use crate::core::process::{LaunchConfig, MinecraftProcess, ProcessEvent};
use crate::utils::fs::{ensure_dir, extract_zip};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

pub struct MinecraftEngine {
    minecraft_dir: PathBuf,
}

impl MinecraftEngine {
    pub fn new<P: AsRef<Path>>(minecraft_dir: P) -> Self {
        Self {
            minecraft_dir: minecraft_dir.as_ref().to_path_buf(),
        }
    }

    /// Prepares and launches Minecraft 1.20.1 (Vanilla or Fabric)
    pub async fn launch(
        &self,
        instance: &Instance,
        settings: &LauncherSettings,
        account: &AccountProfile,
        event_tx: Sender<ProcessEvent>,
    ) -> Result<u32, String> {
        // 1. Resolve version details
        let version_id = &instance.mc_version;
        let version_dir = self.minecraft_dir.join("versions").join(version_id);
        let version_json_path = version_dir.join(format!("{}.json", version_id));
        let client_jar_path = version_dir.join(format!("{}.jar", version_id));

        if !version_json_path.exists() || !client_jar_path.exists() {
            return Err(format!(
                "Minecraft {} is not fully downloaded. Please install it first from Downloads.",
                version_id
            ));
        }

        let version_json_content = std::fs::read_to_string(&version_json_path)
            .map_err(|e| format!("Failed to read version JSON: {}", e))?;
        let pkg: VersionPackage = serde_json::from_str(&version_json_content)
            .map_err(|e| format!("Failed to parse version JSON: {}", e))?;

        // 2. Pick a Java runtime matching the version's javaVersion
        // requirement (e.g. Java 21 for 1.20.5+/1.21, Java 8 for legacy).
        let required_java_major = pkg
            .java_version
            .as_ref()
            .map(|req| req.major_version)
            .unwrap_or_else(|| Self::required_java_major_for(version_id));
        let java_runtime =
            self.resolve_java_runtime(instance, settings, required_java_major)?;
        let _ = event_tx.send(ProcessEvent::LogLine(format!(
            "[NUX] Using Java {} ({}) at {}",
            java_runtime.version_string,
            if java_runtime.is_64bit {
                "64-bit"
            } else {
                "32-bit"
            },
            java_runtime.path.display()
        )));

        // 3. Resolve Classpath & Natives
        let mut classpath = Vec::new();
        let libs_dir = self.minecraft_dir.join("libraries");
        let natives_dir = self.minecraft_dir.join("natives").join(version_id);
        ensure_dir(&natives_dir).map_err(|e| e.to_string())?;

        for lib in &pkg.libraries {
            if !lib.is_applicable_for_linux() {
                continue;
            }

            if let Some(rel) = lib.artifact_path() {
                let lib_path = libs_dir.join(&rel);
                if lib_path.exists() {
                    classpath.push(lib_path);
                }
            }

            // Check if there are Linux native classifiers to extract
            if let Some(downloads) = &lib.downloads {
                if let Some(classifiers) = &downloads.classifiers {
                    if let Some(native_art) = classifiers.get("natives-linux") {
                        if let Some(rel) = &native_art.path {
                            let native_jar = libs_dir.join(rel);
                            if native_jar.exists() {
                                let _ = extract_zip(&native_jar, &natives_dir);
                            }
                        }
                    }
                }
            }
        }

        // Add client jar
        classpath.push(client_jar_path);

        // 4. Build JVM arguments
        let mut jvm_args = Vec::new();
        let ram_mb = instance.ram_mb.max(1024);
        jvm_args.push("-Xms512M".to_string());
        jvm_args.push(format!("-Xmx{}M", ram_mb));

        // GC & Memory optimization for i3-7100U + 8GB Debian Linux
        if settings.enable_performance_gc {
            for flag in settings.preset.recommended_jvm_flags().split_whitespace() {
                jvm_args.push(flag.to_string());
            }
        }

        // Custom JVM args
        if !settings.custom_jvm_args.trim().is_empty() {
            for arg in settings.custom_jvm_args.split_whitespace() {
                jvm_args.push(arg.to_string());
            }
        }

        // Native library path
        jvm_args.push(format!("-Djava.library.path={}", natives_dir.display()));

        // Linux display integration & Wayland/X11 compatibility flags
        jvm_args.push("-Dorg.lwjgl.opengl.Display.enableOSX=false".to_string());

        // 5. Fabric Loader integration (if instance loader is fabric)
        let main_class = if instance.loader == "fabric" {
            // Check if Fabric loader profile exists or if fabric libraries exist in libraries/net/fabricmc
            let fabric_profile_path = self
                .minecraft_dir
                .join("versions")
                .join(format!("fabric-loader-{}", instance.mc_version))
                .join(format!("fabric-loader-{}.json", instance.mc_version));

            // Also check alternate Fabric profiles in versions/
            let alt_fabric = self.find_existing_fabric_version(version_id);

            let fabric_path = alt_fabric.or_else(|| {
                if fabric_profile_path.exists() {
                    Some(fabric_profile_path)
                } else {
                    None
                }
            });
            match fabric_path {
                Some(fabric_path) => {
                    self.merge_fabric_profile(&fabric_path, &mut classpath, &mut jvm_args)?;
                }
                None => {
                    return Err(format!(
                        "Fabric loader profile for Minecraft {} was not found. Install Fabric for this version first, or switch the instance loader to vanilla.",
                        instance.mc_version
                    ));
                }
            }

            // Fabric knot main class
            "net.fabricmc.loader.impl.launch.knot.KnotClient".to_string()
        } else {
            pkg.main_class.clone()
        };

        // 6. Build Game arguments
        let mut game_args = Vec::new();
        game_args.push("--username".to_string());
        game_args.push(account.username.clone());
        game_args.push("--version".to_string());
        game_args.push(version_id.clone());
        game_args.push("--gameDir".to_string());
        game_args.push(instance.game_dir.to_string_lossy().to_string());
        game_args.push("--assetsDir".to_string());
        game_args.push(
            self.minecraft_dir
                .join("assets")
                .to_string_lossy()
                .to_string(),
        );
        game_args.push("--assetIndex".to_string());
        game_args.push(pkg.asset_index.id.clone());
        game_args.push("--uuid".to_string());
        game_args.push(account.uuid.clone());
        game_args.push("--accessToken".to_string());
        game_args.push(account.access_token.clone());
        game_args.push("--userType".to_string());
        game_args.push(
            if account.is_microsoft {
                "msa"
            } else {
                "mojang"
            }
            .to_string(),
        );
        game_args.push("--versionType".to_string());
        game_args.push("release".to_string());

        // Resolution
        if settings.window_width > 0 && settings.window_height > 0 {
            game_args.push("--width".to_string());
            game_args.push(settings.window_width.to_string());
            game_args.push("--height".to_string());
            game_args.push(settings.window_height.to_string());
        }

        let config = LaunchConfig {
            java_binary: java_runtime.path,
            jvm_args,
            classpath,
            main_class,
            game_args,
            game_dir: instance.game_dir.clone(),
        };

        let pid = MinecraftProcess::spawn(config, event_tx)?;
        Ok(pid)
    }

    fn resolve_java_runtime(
        &self,
        instance: &Instance,
        settings: &LauncherSettings,
        required_major: u32,
    ) -> Result<JavaRuntime, String> {
        for configured in [&instance.java_path, &settings.java_path] {
            if let Some(path) = configured {
                if let Some(rt) = JavaRuntime::probe(path) {
                    if Self::is_java_compatible(rt.major_version, required_major) {
                        return Ok(rt);
                    }
                    return Err(format!(
                        "Configured Java {} at {} is not compatible with Minecraft {} (requires Java {}). Pick a different Java in Settings.",
                        rt.major_version,
                        path.display(),
                        instance.mc_version,
                        required_major
                    ));
                }
            }
        }

        let runtimes = discover_java_runtimes(None);
        Self::select_java_runtime(&runtimes, required_major).ok_or_else(|| {
            format!(
                "No compatible Java runtime found for Minecraft {} (requires Java {}). Please install OpenJDK {}.",
                instance.mc_version, required_major, required_major
            )
        })
    }

    /// Legacy Minecraft (<= 1.16) needs Java 8 specifically; newer versions
    /// need at least the required major version.
    fn is_java_compatible(major_version: u32, required_major: u32) -> bool {
        if required_major <= 8 {
            major_version == 8
        } else {
            major_version >= required_major
        }
    }

    /// Picks the smallest compatible major version, preferring 64-bit, so a
    /// 1.21 instance gets Java 21 instead of Java 17 or an untested newer JDK.
    fn select_java_runtime(
        runtimes: &[JavaRuntime],
        required_major: u32,
    ) -> Option<JavaRuntime> {
        runtimes
            .iter()
            .filter(|rt| Self::is_java_compatible(rt.major_version, required_major))
            .min_by_key(|rt| (!rt.is_64bit, rt.major_version))
            .cloned()
    }

    /// Fallback requirement when the version JSON has no `javaVersion`.
    fn required_java_major_for(mc_version: &str) -> u32 {
        let parts: Vec<u32> = mc_version
            .split('.')
            .map(|part| {
                part.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u32>()
                    .unwrap_or(0)
            })
            .collect();
        if parts.len() >= 2 && parts[0] == 1 {
            let minor = parts[1];
            let patch = parts.get(2).copied().unwrap_or(0);
            if minor >= 21 || (minor == 20 && patch >= 5) {
                return 21;
            }
            if minor >= 18 {
                return 17;
            }
            if minor == 17 {
                return 16;
            }
            return 8;
        }
        17
    }

    fn find_existing_fabric_version(&self, mc_version: &str) -> Option<PathBuf> {
        let versions_dir = self.minecraft_dir.join("versions");
        if let Ok(entries) = std::fs::read_dir(versions_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if Self::is_fabric_profile_for(&name, mc_version) {
                    let json_path = entry.path().join(format!("{}.json", name));
                    if json_path.exists() {
                        return Some(json_path);
                    }
                }
            }
        }
        // Never fall back to a Fabric profile built for a different
        // Minecraft version: its loader jars do not match this instance.
        None
    }

    /// A Fabric profile directory matches only when it is a Fabric profile
    /// and one of its `-`-separated name components is exactly the requested
    /// Minecraft version (so `1.20.10` does not match `1.20.1`).
    fn is_fabric_profile_for(profile_name: &str, mc_version: &str) -> bool {
        let lower = profile_name.to_lowercase();
        lower.contains("fabric") && lower.split('-').any(|part| part == mc_version)
    }

    fn merge_fabric_profile(
        &self,
        fabric_json_path: &Path,
        classpath: &mut Vec<PathBuf>,
        jvm_args: &mut Vec<String>,
    ) -> Result<(), String> {
        let content = std::fs::read_to_string(fabric_json_path)
            .map_err(|e| format!("Failed to read Fabric profile: {}", e))?;
        let json: serde_json::Value = serde_json::from_str(&content)
            .map_err(|e| format!("Failed to parse Fabric profile: {}", e))?;

        let libs_dir = self.minecraft_dir.join("libraries");

        if let Some(libs) = json["libraries"].as_array() {
            for lib in libs {
                if let Some(name) = lib["name"].as_str() {
                    // Convert maven coordinate to path
                    let parts: Vec<&str> = name.split(':').collect();
                    if parts.len() >= 3 {
                        let group = parts[0].replace('.', "/");
                        let artifact = parts[1];
                        let version = parts[2];
                        let jar_name = format!("{}-{}.jar", artifact, version);
                        let lib_path = libs_dir
                            .join(group)
                            .join(artifact)
                            .join(version)
                            .join(jar_name);
                        if lib_path.exists() && !classpath.contains(&lib_path) {
                            classpath.insert(0, lib_path); // Fabric loader jars should be first in classpath
                        }
                    }
                }
            }
        }

        if let Some(args) = json["arguments"]["jvm"].as_array() {
            for arg in args {
                if let Some(s) = arg.as_str() {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        let cleaned = if trimmed.starts_with("-D") {
                            trimmed.replace("= ", "=").replace(" =", "=")
                        } else {
                            trimmed.to_string()
                        };
                        if !jvm_args.contains(&cleaned) {
                            jvm_args.push(cleaned);
                        }
                    }
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fabric_profile_must_match_mc_version() {
        assert!(MinecraftEngine::is_fabric_profile_for(
            "fabric-loader-0.15.11-1.20.1",
            "1.20.1"
        ));
        assert!(MinecraftEngine::is_fabric_profile_for(
            "fabric-loader-1.20.1",
            "1.20.1"
        ));
        assert!(!MinecraftEngine::is_fabric_profile_for(
            "fabric-loader-0.15.11-1.21",
            "1.20.1"
        ));
        // Prefix versions must not match by substring.
        assert!(!MinecraftEngine::is_fabric_profile_for(
            "fabric-loader-0.15.11-1.20.10",
            "1.20.1"
        ));
        assert!(!MinecraftEngine::is_fabric_profile_for("1.20.1", "1.20.1"));
    }

    #[test]
    fn find_existing_fabric_version_ignores_other_versions() {
        let base = std::env::temp_dir().join(format!(
            "ad-launcher-fabric-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let other = base.join("versions").join("fabric-loader-0.16.0-1.21");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("fabric-loader-0.16.0-1.21.json"), "{}").unwrap();

        let engine = MinecraftEngine::new(&base);
        assert!(engine.find_existing_fabric_version("1.20.1").is_none());
        assert!(engine.find_existing_fabric_version("1.21").is_some());

        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod java_selection_tests {
    use super::*;

    fn runtime(major_version: u32, is_64bit: bool) -> JavaRuntime {
        JavaRuntime {
            path: PathBuf::from(format!("/usr/lib/jvm/java-{}/bin/java", major_version)),
            version_string: major_version.to_string(),
            major_version,
            is_64bit,
            is_compatible_1_20_1: major_version >= 17,
        }
    }

    #[test]
    fn minecraft_1_21_gets_java_21_not_17() {
        let runtimes = vec![runtime(17, true), runtime(21, true), runtime(25, true)];
        let picked = MinecraftEngine::select_java_runtime(&runtimes, 21).unwrap();
        assert_eq!(picked.major_version, 21);
    }

    #[test]
    fn no_compatible_java_returns_none() {
        let runtimes = vec![runtime(17, true)];
        assert!(MinecraftEngine::select_java_runtime(&runtimes, 21).is_none());
    }

    #[test]
    fn legacy_requires_java_8_exactly() {
        let runtimes = vec![runtime(21, true), runtime(8, true)];
        let picked = MinecraftEngine::select_java_runtime(&runtimes, 8).unwrap();
        assert_eq!(picked.major_version, 8);
        assert!(MinecraftEngine::select_java_runtime(&[runtime(21, true)], 8).is_none());
    }

    #[test]
    fn required_major_fallback_by_version() {
        assert_eq!(MinecraftEngine::required_java_major_for("1.21.1"), 21);
        assert_eq!(MinecraftEngine::required_java_major_for("1.20.6"), 21);
        assert_eq!(MinecraftEngine::required_java_major_for("1.20.1"), 17);
        assert_eq!(MinecraftEngine::required_java_major_for("1.17.1"), 16);
        assert_eq!(MinecraftEngine::required_java_major_for("1.16.5"), 8);
        assert_eq!(MinecraftEngine::required_java_major_for("1.8.9"), 8);
    }
}
