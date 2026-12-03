//! Rule: `hook/unknown-event` — tool-aware hook event validation.
//!
//! Validates hook event names against the tool-specific event list.
//! For `.ai/` marketplace plugins, validates against the union of all tools.

use std::path::Path;

use libaipm_engine_spec::{is_valid_event, Engine, HookEventStatic, HOOK_EVENTS_BY_ENGINE};

use crate::fs::Fs;
use crate::lint::diagnostic::{Diagnostic, Severity};
use crate::lint::rule::Rule;
use crate::lint::Error;

use super::locate_json_key;

/// Collect canonical event names from the given engine-event table (deduplicated, sorted).
fn collect_event_names_from(table: &[(Engine, &[HookEventStatic])]) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = Vec::new();
    for &(_, events) in table {
        for he in events {
            if !names.contains(&he.name) {
                names.push(he.name);
            }
        }
    }
    names.sort_unstable();
    names
}

/// Collect all canonical event names across all engines (deduplicated, sorted).
fn collect_valid_event_names() -> Vec<&'static str> {
    collect_event_names_from(HOOK_EVENTS_BY_ENGINE)
}

/// Checks that hook event names are valid.
pub struct UnknownEvent;

impl Rule for UnknownEvent {
    fn id(&self) -> &'static str {
        "hook/unknown-event"
    }

    fn name(&self) -> &'static str {
        "unknown hook event"
    }

    fn default_severity(&self) -> Severity {
        Severity::Error
    }

    fn help_url(&self) -> Option<&'static str> {
        Some("https://github.com/TheLarkInn/aipm/blob/main/docs/rules/hook/unknown-event.md")
    }

    fn help_text(&self) -> Option<&'static str> {
        Some("use a valid hook event name")
    }

    fn check_file(&self, file_path: &Path, fs: &dyn Fs) -> Result<Vec<Diagnostic>, Error> {
        let Some((source_type, content)) = super::read_hook_preamble(file_path, fs) else {
            return Ok(vec![]);
        };
        let mut diagnostics = Vec::new();
        let parsed: serde_json::Value = match serde_json::from_str(&content) {
            Ok(v) => v,
            Err(e) => {
                return Ok(vec![Diagnostic {
                    rule_id: self.id().to_string(),
                    severity: self.default_severity(),
                    message: format!("failed to parse hooks.json: {e}"),
                    file_path: file_path.to_path_buf(),
                    line: Some(1),
                    col: None,
                    end_line: None,
                    end_col: None,
                    source_type,
                    help_text: None,
                    help_url: None,
                }]);
            },
        };
        let hooks_obj = parsed
            .get("hooks")
            .and_then(serde_json::Value::as_object)
            .or_else(|| parsed.as_object());
        let Some(hooks) = hooks_obj else {
            return Ok(vec![]);
        };
        for key in hooks.keys() {
            if key == "version" || key == "disableAllHooks" || key == "hooks" {
                continue;
            }
            // For .ai marketplace plugins, accept any event recognised by
            // any engine — the union-of-engines rule from the legacy
            // known_events::is_valid_for_any_tool helper, now inlined.
            let valid_for_any = Engine::ALL.iter().any(|&e| is_valid_event(key, e));
            if !valid_for_any {
                let (line, col, end_col) = locate_json_key(&content, key)
                    .map_or((None, None, None), |(l, c, e)| (Some(l), Some(c), Some(e)));
                let valid_names = collect_valid_event_names();
                diagnostics.push(Diagnostic {
                    rule_id: self.id().to_string(),
                    severity: self.default_severity(),
                    message: format!("unknown hook event: {key}"),
                    file_path: file_path.to_path_buf(),
                    line,
                    col,
                    end_line: line,
                    end_col,
                    source_type: source_type.clone(),
                    help_text: Some(format!("valid events: {}", valid_names.join(", "))),
                    help_url: None,
                });
            }
        }
        Ok(diagnostics)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lint::rules::test_helpers::MockFs;

    #[test]
    fn check_file_no_file_returns_empty() {
        let fs = MockFs::new();
        let result = UnknownEvent.check_file(Path::new(".ai/p/hooks/hooks.json"), &fs);
        assert!(result.is_ok());
        assert!(result.ok().unwrap_or_default().is_empty());
    }

    #[test]
    fn check_file_valid_events_no_diagnostic() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/hooks/hooks.json");
        fs.exists.insert(path.clone());
        fs.files.insert(path.clone(), r#"{"PreToolUse": []}"#.to_string());

        let result = UnknownEvent.check_file(&path, &fs);
        assert!(result.is_ok());
        assert!(result.ok().unwrap_or_default().is_empty());
    }

    #[test]
    fn check_file_unknown_event_diagnostic() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/hooks/hooks.json");
        fs.exists.insert(path.clone());
        fs.files.insert(path.clone(), r#"{"InvalidEvent": []}"#.to_string());

        let result = UnknownEvent.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.ok().unwrap_or_default();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].rule_id, "hook/unknown-event");
    }

    #[test]
    fn check_file_unknown_event_lists_valid_events() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/hooks/hooks.json");
        fs.exists.insert(path.clone());
        fs.files.insert(path.clone(), r#"{"InvalidEvent": []}"#.to_string());

        let diags = UnknownEvent.check_file(&path, &fs).ok().unwrap_or_default();
        assert_eq!(diags.len(), 1);
        let help = diags[0].help_text.as_deref().unwrap_or("");
        assert!(help.contains("valid events:"), "help_text should list valid events");
        assert!(
            help.contains("PreToolUse"),
            "help_text should contain at least one known event name"
        );
    }

    #[test]
    fn check_file_malformed_json_error() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/hooks/hooks.json");
        fs.exists.insert(path.clone());
        fs.files.insert(path.clone(), "not json {{{".to_string());

        let result = UnknownEvent.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.ok().unwrap_or_default();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.contains("failed to parse"));
    }

    #[test]
    fn check_file_non_object_json_skipped() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/hooks/hooks.json");
        fs.exists.insert(path.clone());
        fs.files.insert(path.clone(), r#""just a string""#.to_string());

        let result = UnknownEvent.check_file(&path, &fs);
        assert!(result.is_ok());
        assert!(result.ok().unwrap_or_default().is_empty());
    }

    #[test]
    fn check_file_structural_keys_are_skipped() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/hooks/hooks.json");
        fs.exists.insert(path.clone());
        fs.files.insert(
            path.clone(),
            r#"{"version": 1, "disableAllHooks": false, "hooks": []}"#.to_string(),
        );

        let result = UnknownEvent.check_file(&path, &fs);
        assert!(result.is_ok());
        assert!(
            result.ok().unwrap_or_default().is_empty(),
            "structural keys must not be flagged as unknown events"
        );
    }

    #[test]
    fn collect_valid_event_names_non_empty() {
        let names = collect_valid_event_names();
        assert!(!names.is_empty(), "should have at least one valid event name");
    }

    #[test]
    fn collect_valid_event_names_sorted() {
        let names = collect_valid_event_names();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted, "valid event names should be sorted");
    }

    #[test]
    fn collect_event_names_from_deduplicates() {
        static SHARED: HookEventStatic =
            HookEventStatic { name: "SharedEvent", aliases: &[], deprecated: false, notes: None };
        static UNIQUE: HookEventStatic =
            HookEventStatic { name: "UniqueEvent", aliases: &[], deprecated: false, notes: None };
        let table: &[(Engine, &[HookEventStatic])] =
            &[(Engine::Claude, &[SHARED, UNIQUE]), (Engine::Copilot, &[SHARED])];
        let names = collect_event_names_from(table);
        assert_eq!(names, vec!["SharedEvent", "UniqueEvent"]);
    }
}
