use crate::core::mods::ModInfo;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct ModValidationIssue {
    pub level: IssueSeverity,
    pub title: String,
    pub description: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueSeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone)]
pub struct ValidationReport {
    pub total_mods_scanned: usize,
    pub is_valid: bool,
    pub issues: Vec<ModValidationIssue>,
    pub recommendations: Vec<String>,
}

pub struct ModpackValidator;

impl ModpackValidator {
    /// Validates an installed mod list against version, dependencies, duplicates, and conflicts
    pub fn validate_mods(mods: &[ModInfo], mc_version: &str, loader: &str) -> ValidationReport {
        let mut issues = Vec::new();
        let mut recommendations = Vec::new();

        let total = mods.len();
        // Disabled jars do not load, so they must not count as duplicates
        // or as satisfying a dependency.
        let enabled_mods: Vec<&ModInfo> = mods.iter().filter(|m| m.enabled).collect();
        let enabled_total = enabled_mods.len();
        let mut name_map: HashMap<String, Vec<&ModInfo>> = HashMap::new();
        let mut known_ids = HashSet::new();
        let mut known_names = HashSet::new();

        for m in &enabled_mods {
            let key = if m.id.trim().is_empty() {
                m.name.to_lowercase().replace(['-', '_', ' '], "")
            } else {
                m.id.to_lowercase()
            };
            name_map.entry(key).or_default().push(m);
            known_ids.insert(m.id.to_lowercase());
            known_names.insert(m.name.to_lowercase().replace(['-', '_', ' '], ""));
        }

        // 1. Check for duplicate versions of same mod
        for (name, entries) in name_map {
            if entries.len() > 1 {
                issues.push(ModValidationIssue {
                    level: IssueSeverity::Critical,
                    title: format!("Duplicate Mod Detected: {}", name),
                    description: format!(
                        "Multiple jars exist for '{}': {}. Remove older versions to prevent crash.",
                        name,
                        entries
                            .iter()
                            .map(|e| e.file_name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                });
            }
        }

        // 2. Check for Essential Fabric Dependencies
        if loader.to_lowercase() == "fabric" && enabled_total > 0 {
            // The mod id is "fabric-api" while its display name is
            // "Fabric API"; check both instead of the raw display name.
            let has_fabric_api =
                known_ids.contains("fabric-api") || known_names.contains("fabricapi");
            if !has_fabric_api {
                issues.push(ModValidationIssue {
                    level: IssueSeverity::Warning,
                    title: "Missing Fabric API".to_string(),
                    description: "Fabric mods are installed, but Fabric API was not detected. Many mods require Fabric API to initialize.".to_string(),
                });
                recommendations.push("Install Fabric API from the Mods Archive.".to_string());
            }
        }

        // 3. Check for Potato Optimization Synergy (Intel HD 620 target)
        let has_mod = |ids: &[&str]| {
            ids.iter()
                .any(|id| known_ids.contains(*id) || known_names.contains(*id))
        };
        let has_sodium = has_mod(&["sodium", "embeddium"]);
        let has_iris = has_mod(&["iris", "oculus"]);
        let has_lithium = has_mod(&["lithium"]);
        let has_ferrite = has_mod(&["ferritecore"]);

        if !has_sodium && mc_version.starts_with("1.2") {
            recommendations.push(
                "Commission Sodium / Embeddium for 3x - 5x FPS on Intel HD Graphics.".to_string(),
            );
        }
        if has_iris && !has_sodium {
            issues.push(ModValidationIssue {
                level: IssueSeverity::Warning,
                title: "Iris Shaders Without Sodium".to_string(),
                description: "Iris shaders require Sodium for rendering pipeline hooks."
                    .to_string(),
            });
        }
        if !has_lithium && enabled_total > 5 {
            recommendations
                .push("Add Lithium for server physics & tick loop optimization.".to_string());
        }
        if !has_ferrite && enabled_total > 15 {
            recommendations
                .push("Add FerriteCore to reduce memory allocation footprint by ~40%.".to_string());
        }

        let is_valid = !issues.iter().any(|i| i.level == IssueSeverity::Critical);

        ValidationReport {
            total_mods_scanned: total,
            is_valid,
            issues,
            recommendations,
        }
    }
}
