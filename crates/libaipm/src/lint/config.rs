//! Lint configuration from `[workspace.lints]` in `aipm.toml`.

use std::collections::BTreeMap;

use super::diagnostic::Severity;

/// Parsed lint configuration.
#[derive(Debug, Clone, Default)]
pub struct Config {
    /// Global ignore paths (from `[workspace.lints.ignore].paths`).
    pub ignore_paths: Vec<String>,
    /// Per-rule overrides keyed by rule ID.
    pub rule_overrides: BTreeMap<String, RuleOverride>,
}

/// Override for a single lint rule.
#[derive(Debug, Clone)]
pub enum RuleOverride {
    /// Suppress the rule entirely.
    Allow,
    /// Simple severity override.
    Level(Severity),
    /// Detailed override with optional severity, per-rule ignore paths, and custom options.
    ///
    /// `level: None` means "use the rule's own default severity" — useful when only
    /// `ignore` or custom option keys (e.g. `lines`, `characters`) are set.
    Detailed {
        /// Severity level override (`None` = keep rule default).
        level: Option<Severity>,
        /// Per-rule ignore paths (globs).
        ignore: Vec<String>,
        /// Per-rule custom options forwarded from the TOML config.
        options: BTreeMap<String, toml::Value>,
    },
}

impl Config {
    /// Check if a rule is suppressed (set to `"allow"` in config).
    pub fn is_suppressed(&self, rule_id: &str) -> bool {
        matches!(self.rule_overrides.get(rule_id), Some(RuleOverride::Allow))
    }

    /// Get the severity override for a rule, if any.
    pub fn severity_override(&self, rule_id: &str) -> Option<Severity> {
        match self.rule_overrides.get(rule_id) {
            Some(RuleOverride::Level(s)) => Some(*s),
            Some(RuleOverride::Detailed { level, .. }) => *level,
            _ => None,
        }
    }

    /// Get per-rule ignore paths, if any.
    pub fn rule_ignore_paths(&self, rule_id: &str) -> &[String] {
        match self.rule_overrides.get(rule_id) {
            Some(RuleOverride::Detailed { ignore, .. }) => ignore,
            _ => &[],
        }
    }

    /// Get per-rule custom options, if any.
    ///
    /// Returns the options `BTreeMap` for `Detailed` overrides, or an empty map otherwise.
    pub fn rule_options<'a>(&'a self, rule_id: &str) -> &'a BTreeMap<String, toml::Value> {
        static EMPTY: std::sync::OnceLock<BTreeMap<String, toml::Value>> =
            std::sync::OnceLock::new();
        if let Some(RuleOverride::Detailed { options, .. }) = self.rule_overrides.get(rule_id) {
            options
        } else {
            EMPTY.get_or_init(BTreeMap::new)
        }
    }
}

/// Load lint configuration from `aipm.toml` in the given directory.
///
/// Returns `Config::default()` when the file is missing, unreadable, or
/// unparseable.  This mirrors the behaviour the CLI expects: a missing
/// config is never an error.
pub fn load(dir: &std::path::Path) -> Config {
    let manifest_path = dir.join("aipm.toml");
    let content = match std::fs::read_to_string(&manifest_path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tracing::debug!(path = %manifest_path.display(), "no aipm.toml found, using default lint config");
            return Config::default();
        },
        Err(e) => {
            tracing::warn!(
                path = %manifest_path.display(),
                error = %e,
                "failed to read aipm.toml, using default lint config"
            );
            return Config::default();
        },
    };
    load_from_str(&content)
}

/// Parse lint configuration from an already-read `aipm.toml` string.
///
/// Returns `Config::default()` when the TOML is invalid or the
/// `[workspace.lints]` section is absent.
pub fn load_from_str(content: &str) -> Config {
    let manifest = match toml::from_str::<toml::Value>(content) {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!(
                error = %e,
                "failed to parse aipm.toml, using default lint config"
            );
            return Config::default();
        },
    };

    let mut config = Config::default();

    let Some(workspace) = manifest.get("workspace") else {
        return config;
    };
    let Some(lints) = workspace.get("lints") else {
        return config;
    };
    let Some(lints_table) = lints.as_table() else {
        return config;
    };

    if let Some(ignore) = lints_table.get("ignore") {
        if let Some(paths) = ignore.get("paths").and_then(toml::Value::as_array) {
            for p in paths {
                if let Some(s) = p.as_str() {
                    config.ignore_paths.push(s.to_string());
                }
            }
        }
    }

    for (key, value) in lints_table {
        if key == "ignore" {
            continue;
        }
        if let Some(s) = value.as_str() {
            if s == "allow" {
                config.rule_overrides.insert(key.clone(), RuleOverride::Allow);
            } else if let Some(severity) = Severity::from_str_config(s) {
                config.rule_overrides.insert(key.clone(), RuleOverride::Level(severity));
            }
        } else if let Some(table) = value.as_table() {
            let level = table
                .get("level")
                .and_then(toml::Value::as_str)
                .and_then(Severity::from_str_config);
            let ignore: Vec<String> =
                table.get("ignore").and_then(toml::Value::as_array).map_or_else(Vec::new, |arr| {
                    arr.iter().filter_map(toml::Value::as_str).map(String::from).collect()
                });
            let options: BTreeMap<String, toml::Value> = table
                .iter()
                .filter(|(k, _)| *k != "level" && *k != "ignore")
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if level.is_some() || !ignore.is_empty() || !options.is_empty() {
                config
                    .rule_overrides
                    .insert(key.clone(), RuleOverride::Detailed { level, ignore, options });
            }
        }
    }

    config
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_has_no_overrides() {
        let config = Config::default();
        assert!(config.ignore_paths.is_empty());
        assert!(config.rule_overrides.is_empty());
    }

    #[test]
    fn is_suppressed_returns_true_for_allow() {
        let mut config = Config::default();
        config.rule_overrides.insert("skill/oversized".to_string(), RuleOverride::Allow);
        assert!(config.is_suppressed("skill/oversized"));
        assert!(!config.is_suppressed("skill/missing-name"));
    }

    #[test]
    fn severity_override_returns_level() {
        let mut config = Config::default();
        config
            .rule_overrides
            .insert("skill/missing-description".to_string(), RuleOverride::Level(Severity::Error));
        assert_eq!(config.severity_override("skill/missing-description"), Some(Severity::Error));
        assert_eq!(config.severity_override("nonexistent"), None);
    }

    #[test]
    fn severity_override_from_detailed() {
        let mut config = Config::default();
        config.rule_overrides.insert(
            "plugin/broken-paths".to_string(),
            RuleOverride::Detailed {
                level: Some(Severity::Warning),
                ignore: vec!["examples/**".to_string()],
                options: BTreeMap::new(),
            },
        );
        assert_eq!(config.severity_override("plugin/broken-paths"), Some(Severity::Warning));
    }

    #[test]
    fn severity_override_none_level_in_detailed_returns_none() {
        let mut config = Config::default();
        config.rule_overrides.insert(
            "instructions/oversized".to_string(),
            RuleOverride::Detailed { level: None, ignore: vec![], options: BTreeMap::new() },
        );
        // No level override → rule uses its own default
        assert_eq!(config.severity_override("instructions/oversized"), None);
    }

    #[test]
    fn rule_ignore_paths_returns_empty_for_simple() {
        let mut config = Config::default();
        config
            .rule_overrides
            .insert("skill/oversized".to_string(), RuleOverride::Level(Severity::Error));
        assert!(config.rule_ignore_paths("skill/oversized").is_empty());
    }

    #[test]
    fn rule_ignore_paths_returns_paths_for_detailed() {
        let mut config = Config::default();
        config.rule_overrides.insert(
            "plugin/broken-paths".to_string(),
            RuleOverride::Detailed {
                level: Some(Severity::Error),
                ignore: vec!["examples/**".to_string(), "vendor/**".to_string()],
                options: BTreeMap::new(),
            },
        );
        let paths = config.rule_ignore_paths("plugin/broken-paths");
        assert_eq!(paths.len(), 2);
    }

    #[test]
    fn is_suppressed_returns_false_for_level() {
        let mut config = Config::default();
        config
            .rule_overrides
            .insert("skill/oversized".to_string(), RuleOverride::Level(Severity::Warning));
        assert!(!config.is_suppressed("skill/oversized"));
    }

    #[test]
    fn severity_override_returns_none_for_allow() {
        let mut config = Config::default();
        config.rule_overrides.insert("skill/oversized".to_string(), RuleOverride::Allow);
        assert_eq!(config.severity_override("skill/oversized"), None);
    }

    #[test]
    fn rule_override_detailed_with_options_stores_and_returns() {
        let mut config = Config::default();
        let mut opts = BTreeMap::new();
        opts.insert("lines".to_string(), toml::Value::Integer(200));
        config.rule_overrides.insert(
            "instructions/oversized".to_string(),
            RuleOverride::Detailed { level: Some(Severity::Error), ignore: vec![], options: opts },
        );
        let returned = config.rule_options("instructions/oversized");
        assert_eq!(returned.get("lines"), Some(&toml::Value::Integer(200)));
    }

    #[test]
    fn rule_options_empty_for_allow_variant() {
        let mut config = Config::default();
        config.rule_overrides.insert("skill/oversized".to_string(), RuleOverride::Allow);
        assert!(config.rule_options("skill/oversized").is_empty());
    }

    #[test]
    fn rule_options_empty_for_level_variant() {
        let mut config = Config::default();
        config
            .rule_overrides
            .insert("skill/oversized".to_string(), RuleOverride::Level(Severity::Warning));
        assert!(config.rule_options("skill/oversized").is_empty());
    }

    #[test]
    fn rule_options_empty_for_missing_rule() {
        let config = Config::default();
        assert!(config.rule_options("nonexistent/rule").is_empty());
    }
}

#[cfg(test)]
mod load_config_tests {
    use super::*;

    #[test]
    fn load_from_str_returns_default_for_invalid_toml() {
        let config = load_from_str("{{not valid toml");
        assert!(config.rule_overrides.is_empty());
        assert!(config.ignore_paths.is_empty());
    }

    #[test]
    fn load_from_str_returns_default_when_no_workspace() {
        let config = load_from_str("[package]\nname = \"test\"\n");
        assert!(config.rule_overrides.is_empty());
    }

    #[test]
    fn load_from_str_returns_default_when_no_lints() {
        let config = load_from_str("[workspace]\nmembers = []\n");
        assert!(config.rule_overrides.is_empty());
    }

    #[test]
    fn load_from_str_returns_default_when_lints_not_a_table() {
        let config = load_from_str("[workspace]\nlints = 42\n");
        assert!(config.rule_overrides.is_empty());
    }

    #[test]
    fn load_from_str_parses_allow_rule() {
        let toml = "[workspace.lints]\n\"skill/oversized\" = \"allow\"\n";
        let config = load_from_str(toml);
        assert!(config.is_suppressed("skill/oversized"));
    }

    #[test]
    fn load_from_str_parses_severity_level() {
        let toml = "[workspace.lints]\n\"skill/missing-name\" = \"error\"\n";
        let config = load_from_str(toml);
        assert_eq!(config.severity_override("skill/missing-name"), Some(Severity::Error));
    }

    #[test]
    fn load_from_str_parses_detailed_override() {
        let toml = r#"
[workspace.lints."instructions/oversized"]
level = "warn"
ignore = ["examples/**"]
lines = 200
"#;
        let config = load_from_str(toml);
        assert_eq!(config.severity_override("instructions/oversized"), Some(Severity::Warning));
        assert_eq!(config.rule_ignore_paths("instructions/oversized"), &["examples/**"]);
        assert_eq!(
            config.rule_options("instructions/oversized").get("lines"),
            Some(&toml::Value::Integer(200))
        );
    }

    #[test]
    fn load_from_str_parses_ignore_paths() {
        let toml = "[workspace.lints.ignore]\npaths = [\"vendor/**\"]\n";
        let config = load_from_str(toml);
        assert_eq!(config.ignore_paths, vec!["vendor/**"]);
    }

    #[test]
    fn load_from_str_skips_unknown_string_values() {
        let toml = "[workspace.lints]\n\"skill/oversized\" = \"banana\"\n";
        let config = load_from_str(toml);
        assert!(config.rule_overrides.is_empty());
    }

    #[test]
    fn load_from_str_skips_non_string_entries_in_ignore_paths() {
        let toml = "[workspace.lints.ignore]\npaths = [42, \"valid/**\"]\n";
        let config = load_from_str(toml);
        assert_eq!(config.ignore_paths, vec!["valid/**"]);
    }

    #[test]
    fn load_from_str_empty_table_rule_produces_no_override() {
        let toml = "[workspace.lints.\"skill/empty\"]\n";
        let config = load_from_str(toml);
        assert!(config.rule_overrides.is_empty());
    }

    #[test]
    fn load_from_str_non_string_non_table_value_ignored() {
        let toml = "[workspace.lints]\n\"skill/oversized\" = 42\n";
        let config = load_from_str(toml);
        assert!(config.rule_overrides.is_empty());
    }

    #[test]
    fn load_from_str_ignore_without_paths_key() {
        let toml = "[workspace.lints.ignore]\nfoo = \"bar\"\n";
        let config = load_from_str(toml);
        assert!(config.ignore_paths.is_empty());
    }

    #[test]
    fn load_from_str_detailed_without_level_uses_ignore_only() {
        let toml = r#"
[workspace.lints."plugin/broken-paths"]
ignore = ["vendor/**"]
"#;
        let config = load_from_str(toml);
        assert_eq!(config.severity_override("plugin/broken-paths"), None);
        assert_eq!(config.rule_ignore_paths("plugin/broken-paths"), &["vendor/**"]);
    }

    #[test]
    fn load_missing_dir_returns_default() {
        let config = load(std::path::Path::new("/nonexistent/path/to/nowhere"));
        assert!(config.rule_overrides.is_empty());
    }

    #[test]
    fn load_reads_file_from_disk() {
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            tmp.path().join("aipm.toml"),
            "[workspace.lints]\n\"skill/oversized\" = \"allow\"\n",
        )
        .expect("write aipm.toml");
        let config = load(tmp.path());
        assert!(config.is_suppressed("skill/oversized"));
    }
}
