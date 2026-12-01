//! Rule: `plugin/runtime-requirements`
//!
//! Validates the `[environment]` section of `aipm.toml` manifests:
//! - `environment.runtime` values must be valid semver requirements
//! - `environment.aipm` must be a valid semver requirement
//! - `environment.requires` entries must be non-empty
//! - `environment.platforms` entries should be known platform names

use std::path::Path;

use crate::fs::Fs;
use crate::lint::diagnostic::{Diagnostic, Severity};
use crate::lint::rule::Rule;

/// Known platform identifiers that plugins may declare.
const KNOWN_PLATFORMS: &[&str] = &["windows", "linux", "macos"];

/// Validates runtime requirements in the `[environment]` section of `aipm.toml`.
pub struct RuntimeRequirements;

impl Rule for RuntimeRequirements {
    fn id(&self) -> &'static str {
        "plugin/runtime-requirements"
    }

    fn name(&self) -> &'static str {
        "valid runtime requirements in [environment]"
    }

    fn default_severity(&self) -> Severity {
        Severity::Error
    }

    fn help_url(&self) -> Option<&'static str> {
        Some("https://github.com/TheLarkInn/aipm/blob/main/docs/rules/plugin/runtime-requirements.md")
    }

    fn help_text(&self) -> Option<&'static str> {
        Some("fix the [environment] section in aipm.toml to use valid values")
    }

    fn check_file(
        &self,
        file_path: &Path,
        fs: &dyn Fs,
    ) -> Result<Vec<Diagnostic>, super::super::Error> {
        Ok(check_runtime_requirements(file_path, fs))
    }
}

fn check_runtime_requirements(file_path: &Path, fs: &dyn Fs) -> Vec<Diagnostic> {
    let Ok(content) = fs.read_to_string(file_path) else {
        return vec![];
    };

    let manifest: toml::Value = match toml::from_str(&content) {
        Ok(v) => v,
        Err(_) => return vec![],
    };

    let Some(env) = manifest.get("environment") else {
        return vec![];
    };

    let source_type = super::scan::source_type_from_path(file_path).to_string();
    let mut diagnostics = Vec::new();

    check_runtime_map(env, file_path, &source_type, &content, &mut diagnostics);
    check_aipm_field(env, file_path, &source_type, &content, &mut diagnostics);
    check_requires(env, file_path, &source_type, &content, &mut diagnostics);
    check_platforms(env, file_path, &source_type, &content, &mut diagnostics);

    diagnostics
}

fn find_line_col(content: &str, needle: &str) -> Option<(usize, usize)> {
    for (i, line) in content.lines().enumerate() {
        if let Some(col) = line.find(needle) {
            return Some((i + 1, col + 1));
        }
    }
    None
}

fn make_diag(
    file_path: &Path,
    source_type: &str,
    severity: Severity,
    message: String,
    content: &str,
    search_hint: Option<&str>,
) -> Diagnostic {
    let (line, col) = search_hint.and_then(|hint| find_line_col(content, hint)).unzip();
    Diagnostic {
        rule_id: "plugin/runtime-requirements".to_string(),
        severity,
        message,
        file_path: file_path.to_path_buf(),
        line,
        col,
        end_line: None,
        end_col: None,
        source_type: source_type.to_string(),
        help_text: None,
        help_url: None,
    }
}

fn check_runtime_map(
    env: &toml::Value,
    file_path: &Path,
    source_type: &str,
    content: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(runtime) = env.get("runtime") else {
        return;
    };
    let Some(table) = runtime.as_table() else {
        diagnostics.push(make_diag(
            file_path,
            source_type,
            Severity::Error,
            "[environment.runtime] must be a table of key = \"version-requirement\" pairs"
                .to_string(),
            content,
            Some("[environment.runtime]"),
        ));
        return;
    };
    for (key, value) in table {
        let Some(req_str) = value.as_str() else {
            diagnostics.push(make_diag(
                file_path,
                source_type,
                Severity::Error,
                format!("[environment.runtime] value for '{key}' must be a string"),
                content,
                Some(key),
            ));
            continue;
        };
        if req_str.trim().is_empty() {
            diagnostics.push(make_diag(
                file_path,
                source_type,
                Severity::Error,
                format!("[environment.runtime] value for '{key}' must not be empty"),
                content,
                Some(key),
            ));
        } else if semver::VersionReq::parse(req_str).is_err() {
            diagnostics.push(make_diag(
                file_path,
                source_type,
                Severity::Error,
                format!(
                    "[environment.runtime] value for '{key}' is not a valid semver requirement: \
                     {req_str}"
                ),
                content,
                Some(key),
            ));
        }
    }
}

fn check_aipm_field(
    env: &toml::Value,
    file_path: &Path,
    source_type: &str,
    content: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(aipm) = env.get("aipm") else {
        return;
    };
    let Some(aipm_str) = aipm.as_str() else {
        diagnostics.push(make_diag(
            file_path,
            source_type,
            Severity::Error,
            "[environment].aipm must be a string".to_string(),
            content,
            Some("aipm"),
        ));
        return;
    };
    if aipm_str.trim().is_empty() {
        diagnostics.push(make_diag(
            file_path,
            source_type,
            Severity::Error,
            "[environment].aipm must not be empty".to_string(),
            content,
            Some("aipm"),
        ));
    } else if semver::VersionReq::parse(aipm_str).is_err() {
        diagnostics.push(make_diag(
            file_path,
            source_type,
            Severity::Error,
            format!("[environment].aipm is not a valid semver requirement: {aipm_str}"),
            content,
            Some("aipm"),
        ));
    }
}

fn check_requires(
    env: &toml::Value,
    file_path: &Path,
    source_type: &str,
    content: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(requires) = env.get("requires") else {
        return;
    };
    let Some(arr) = requires.as_array() else {
        diagnostics.push(make_diag(
            file_path,
            source_type,
            Severity::Error,
            "[environment].requires must be an array of strings".to_string(),
            content,
            Some("requires"),
        ));
        return;
    };
    for (i, item) in arr.iter().enumerate() {
        let Some(s) = item.as_str() else {
            diagnostics.push(make_diag(
                file_path,
                source_type,
                Severity::Error,
                format!("[environment].requires[{i}] must be a string"),
                content,
                Some("requires"),
            ));
            continue;
        };
        if s.trim().is_empty() {
            diagnostics.push(make_diag(
                file_path,
                source_type,
                Severity::Error,
                format!("[environment].requires[{i}] must not be empty"),
                content,
                Some("requires"),
            ));
        }
    }
}

fn check_platforms(
    env: &toml::Value,
    file_path: &Path,
    source_type: &str,
    content: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(platforms) = env.get("platforms") else {
        return;
    };
    let Some(arr) = platforms.as_array() else {
        diagnostics.push(make_diag(
            file_path,
            source_type,
            Severity::Warning,
            "[environment].platforms must be an array of strings".to_string(),
            content,
            Some("platforms"),
        ));
        return;
    };
    for (i, item) in arr.iter().enumerate() {
        let Some(s) = item.as_str() else {
            diagnostics.push(make_diag(
                file_path,
                source_type,
                Severity::Warning,
                format!("[environment].platforms[{i}] must be a string"),
                content,
                Some("platforms"),
            ));
            continue;
        };
        if s.trim().is_empty() {
            diagnostics.push(make_diag(
                file_path,
                source_type,
                Severity::Warning,
                format!("[environment].platforms[{i}] must not be empty"),
                content,
                Some("platforms"),
            ));
        } else if !KNOWN_PLATFORMS.contains(&s) {
            diagnostics.push(make_diag(
                file_path,
                source_type,
                Severity::Warning,
                format!(
                    "[environment].platforms[{i}] has unknown platform '{s}'; \
                     known platforms are: {}",
                    KNOWN_PLATFORMS.join(", ")
                ),
                content,
                Some(s),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lint::rules::test_helpers::MockFs;
    use std::path::PathBuf;

    fn make_fs(plugin: &str, content: &str) -> (PathBuf, MockFs) {
        let path = PathBuf::from(format!(".ai/{plugin}/aipm.toml"));
        let mut fs = MockFs::new();
        fs.files.insert(path.clone(), content.to_string());
        (path, fs)
    }

    #[test]
    fn no_environment_section_no_diagnostics() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        assert!(result.unwrap().is_empty());
    }

    #[test]
    fn valid_environment_no_diagnostics() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
requires = ["git", "node"]
aipm = ">=0.5.0"
platforms = ["linux", "macos"]

[environment.runtime]
node = ">=18.0.0"
python = "^3.10"
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        assert!(result.unwrap().is_empty());
    }

    #[test]
    fn invalid_runtime_semver_emits_error() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment.runtime]
node = "not_valid!!"
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("not a valid semver requirement"));
        assert!(diags[0].message.contains("node"));
    }

    #[test]
    fn empty_runtime_value_emits_error() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment.runtime]
node = ""
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("must not be empty"));
    }

    #[test]
    fn non_string_runtime_value_emits_error() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment.runtime]
node = 18
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("must be a string"));
    }

    #[test]
    fn invalid_aipm_semver_emits_error() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
aipm = "bad!version"
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("not a valid semver requirement"));
        assert!(diags[0].message.contains("aipm"));
    }

    #[test]
    fn empty_aipm_emits_error() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
aipm = ""
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("must not be empty"));
    }

    #[test]
    fn non_string_aipm_emits_error() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
aipm = 42
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("must be a string"));
    }

    #[test]
    fn empty_requires_entry_emits_error() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
requires = ["git", ""]
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("must not be empty"));
    }

    #[test]
    fn non_string_requires_entry_emits_error() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
requires = ["git", 42]
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("must be a string"));
    }

    #[test]
    fn non_array_requires_emits_error() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
requires = "git"
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("must be an array"));
    }

    #[test]
    fn unknown_platform_emits_warning() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
platforms = ["linux", "freebsd"]
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, Severity::Warning);
        assert!(diags[0].message.contains("freebsd"));
        assert!(diags[0].message.contains("unknown platform"));
    }

    #[test]
    fn empty_platform_emits_warning() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
platforms = [""]
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, Severity::Warning);
        assert!(diags[0].message.contains("must not be empty"));
    }

    #[test]
    fn non_array_platforms_emits_warning() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
platforms = "linux"
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, Severity::Warning);
        assert!(diags[0].message.contains("must be an array"));
    }

    #[test]
    fn non_string_platform_emits_warning() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
platforms = [42]
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, Severity::Warning);
    }

    #[test]
    fn unreadable_file_returns_empty() {
        let fs = MockFs::new();
        let result = RuntimeRequirements.check_file(Path::new(".ai/p/aipm.toml"), &fs);
        assert!(result.is_ok());
        assert!(result.unwrap().is_empty());
    }

    #[test]
    fn malformed_toml_returns_empty() {
        let (path, fs) = make_fs("p", "{{invalid toml");
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        assert!(result.unwrap().is_empty());
    }

    #[test]
    fn multiple_errors_across_fields() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
aipm = "bad!"
requires = [""]
platforms = ["unknown-os"]

[environment.runtime]
node = "also-bad!"
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert!(diags.len() >= 4);
    }

    #[test]
    fn runtime_not_a_table_emits_error() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
runtime = "not-a-table"
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("must be a table"));
    }

    #[test]
    fn line_numbers_reported_for_runtime_key() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment.runtime]
node = "bad!"
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].line.is_some());
    }

    #[test]
    fn valid_semver_ranges_accepted() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
aipm = "^1.0"

[environment.runtime]
node = ">=18.0.0, <21.0.0"
python = "~3.10"
ruby = ">=3.0"
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        assert!(result.unwrap().is_empty());
    }

    #[test]
    fn whitespace_only_requires_treated_as_empty() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
requires = ["  "]
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("must not be empty"));
    }

    #[test]
    fn whitespace_only_aipm_treated_as_empty() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment]
aipm = "  "
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("must not be empty"));
    }

    #[test]
    fn whitespace_only_runtime_value_treated_as_empty() {
        let (path, fs) = make_fs(
            "p",
            r#"
[package]
name = "p"
version = "0.1.0"

[environment.runtime]
node = "  "
"#,
        );
        let result = RuntimeRequirements.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.unwrap();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("must not be empty"));
    }
}
