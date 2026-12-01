//! Copilot CLI tool adaptor for `aipm init`.
//!
//! Creates `.github/copilot-instructions.md` and `.github/copilot/settings.json`
//! so GitHub Copilot CLI can discover the `.ai/` local marketplace.
//! The instructions file is written once (preserves user content when already
//! present); the settings file is read-modify-written to add
//! `extraKnownMarketplaces` pointing to `.ai/`.

use std::path::Path;

use libaipm_engine_spec::{paths, Engine};

use crate::fs::Fs;
use crate::workspace_init::{Error, ToolAdaptor};

/// Configures GitHub Copilot CLI to discover the `.ai/` local marketplace.
pub struct Adaptor;

impl ToolAdaptor for Adaptor {
    fn name(&self) -> &'static str {
        "Copilot CLI"
    }

    fn engine(&self) -> Engine {
        Engine::Copilot
    }

    fn apply(
        &self,
        dir: &Path,
        no_starter: bool,
        marketplace_name: &str,
        fs: &dyn Fs,
    ) -> Result<bool, Error> {
        let github_dir = dir.join(paths::GITHUB_DOT);
        let mut changed = false;

        // --- copilot-instructions.md (write-once) ---
        let instructions_path = github_dir.join("copilot-instructions.md");
        if !fs.exists(&instructions_path) {
            fs.create_dir_all(&github_dir)?;
            let body = generate_copilot_instructions_template(no_starter, marketplace_name);
            fs.write_file(&instructions_path, body.as_bytes())?;
            changed = true;
        }

        // --- .github/copilot/settings.json (read-modify-write) ---
        let copilot_dir = github_dir.join("copilot");
        let settings_path = copilot_dir.join("settings.json");

        fs.create_dir_all(&copilot_dir)?;

        let mut settings: serde_json::Value = match fs.read_to_string(&settings_path) {
            Ok(content) => serde_json::from_str(&content)
                .map_err(|source| Error::JsonParse { path: settings_path.clone(), source })?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                serde_json::Value::Object(serde_json::Map::new())
            },
            Err(e) => return Err(Error::Io(e)),
        };

        if !settings.is_object() {
            return Err(Error::JsonParse {
                path: settings_path,
                source: serde_json::Error::io(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "expected JSON object",
                )),
            });
        }

        let mp_changed = crate::generate::settings::add_known_marketplace(
            &mut settings,
            marketplace_name,
            "local",
        );

        let ep_changed = if no_starter {
            false
        } else {
            let starter_key = format!("starter-aipm-plugin@{marketplace_name}");
            crate::generate::settings::enable_plugin(&mut settings, &starter_key)
        };

        if mp_changed || ep_changed {
            crate::generate::settings::write(fs, &settings_path, &settings)?;
            changed = true;
        }

        Ok(changed)
    }
}

/// Build the templated body for `.github/copilot-instructions.md`.
///
/// Always includes a marketplace pointer line; conditionally appends a
/// starter-plugin section gated on `no_starter`. Wrapped in BEGIN/END
/// markers so a future merge-into-existing-file path can locate and
/// rewrite the managed region without touching surrounding user content.
fn generate_copilot_instructions_template(no_starter: bool, marketplace_name: &str) -> String {
    let starter_block = if no_starter {
        String::new()
    } else {
        format!(
            "\n## Default plugin\n\n\
             This project bundles the `starter-aipm-plugin@{marketplace_name}` plugin.\n"
        )
    };
    format!(
        "# Copilot Instructions\n\n\
         This project uses [aipm](https://github.com/TheLarkInn/aipm) to manage AI plugins.\n\
         The local marketplace lives at `.ai/` and is registered as `{marketplace_name}`.\n\
         {starter_block}\n\
         <!-- aipm marketplace pointer; do not edit between markers -->\n\
         <!-- AIPM_MARKETPLACE: {marketplace_name} -->\n",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::Real;

    fn make_temp_dir(name: &str) -> std::path::PathBuf {
        let tmp = std::env::temp_dir().join(format!("aipm-test-copilot-{name}"));
        if tmp.exists() {
            let _ = std::fs::remove_dir_all(&tmp);
        }
        let _ = std::fs::create_dir_all(&tmp);
        tmp
    }

    fn cleanup(path: &Path) {
        let _ = std::fs::remove_dir_all(path);
    }

    fn read_settings(tmp: &Path) -> serde_json::Value {
        let content =
            std::fs::read_to_string(tmp.join(".github/copilot/settings.json")).unwrap_or_default();
        serde_json::from_str(&content).unwrap_or_default()
    }

    /// Covers the `if tmp.exists()` True branch in `make_temp_dir`: when the
    /// directory already exists before `make_temp_dir` is called, the helper
    /// removes the old tree so tests start with a clean slate.
    #[test]
    fn make_temp_dir_cleans_up_pre_existing_directory() {
        let name = "cleanup-existing";
        let tmp = std::env::temp_dir().join(format!("aipm-test-copilot-{name}"));
        let _ = std::fs::create_dir_all(&tmp);
        let _ = std::fs::write(tmp.join("sentinel.txt"), b"old content");
        assert!(tmp.exists(), "pre-condition: directory must exist before make_temp_dir");

        let result = make_temp_dir(name);
        assert!(result.exists(), "make_temp_dir must create the directory");
        assert!(
            !result.join("sentinel.txt").exists(),
            "sentinel file must be removed by make_temp_dir cleanup"
        );

        cleanup(&result);
    }

    #[test]
    fn adaptor_reports_copilot_engine_and_name() {
        let adaptor = Adaptor;
        assert_eq!(adaptor.engine(), Engine::Copilot);
        assert_eq!(adaptor.name(), "Copilot CLI");
    }

    #[test]
    fn copilot_instructions_and_settings_created_when_absent() {
        let tmp = make_temp_dir("fresh");
        let adaptor = Adaptor;
        let result = adaptor.apply(&tmp, false, "local-repo-plugins", &Real);
        assert!(result.is_ok_and(|v| v), "fresh apply must return Ok(true)");

        let content = std::fs::read_to_string(tmp.join(".github/copilot-instructions.md"));
        assert!(content.is_ok());
        let body = content.unwrap_or_default();
        assert!(body.contains("# Copilot Instructions"));
        assert!(body.contains("local-repo-plugins"));
        assert!(body.contains("starter-aipm-plugin@local-repo-plugins"));
        assert!(body.contains("AIPM_MARKETPLACE: local-repo-plugins"));

        let settings = read_settings(&tmp);
        assert!(
            settings
                .get("extraKnownMarketplaces")
                .and_then(|e| e.get("local-repo-plugins"))
                .is_some(),
            "extraKnownMarketplaces must contain the marketplace"
        );
        assert_eq!(
            settings
                .get("extraKnownMarketplaces")
                .and_then(|e| e.get("local-repo-plugins"))
                .and_then(|e| e.get("source"))
                .and_then(|s| s.get("source"))
                .and_then(serde_json::Value::as_str),
            Some("local"),
            "marketplace source type must be local for Copilot"
        );
        assert!(
            settings
                .get("enabledPlugins")
                .and_then(|e| e.get("starter-aipm-plugin@local-repo-plugins"))
                .is_some(),
            "enabledPlugins must contain the starter plugin"
        );

        cleanup(&tmp);
    }

    #[test]
    fn copilot_instructions_skipped_but_settings_created_when_instructions_present() {
        let tmp = make_temp_dir("preserve");
        let _ = std::fs::create_dir_all(tmp.join(".github"));
        let user_content = "# My Custom Instructions\n\nNothing to see here.\n";
        let _ = std::fs::write(tmp.join(".github/copilot-instructions.md"), user_content);

        let adaptor = Adaptor;
        let result = adaptor.apply(&tmp, false, "local-repo-plugins", &Real);
        assert!(result.is_ok_and(|v| v), "settings.json creation must yield Ok(true)");

        let content = std::fs::read_to_string(tmp.join(".github/copilot-instructions.md"))
            .unwrap_or_default();
        assert_eq!(content, user_content, "user content must be preserved");

        let settings = read_settings(&tmp);
        assert!(
            settings
                .get("extraKnownMarketplaces")
                .and_then(|e| e.get("local-repo-plugins"))
                .is_some(),
            "extraKnownMarketplaces must be written even when instructions exist"
        );

        cleanup(&tmp);
    }

    #[test]
    fn idempotent_when_both_files_already_configured() {
        let tmp = make_temp_dir("idempotent");
        let adaptor = Adaptor;

        let first = adaptor.apply(&tmp, false, "local-repo-plugins", &Real);
        assert!(first.is_ok_and(|v| v));

        let second = adaptor.apply(&tmp, false, "local-repo-plugins", &Real);
        assert!(second.is_ok_and(|v| !v), "second apply must be a no-op");

        cleanup(&tmp);
    }

    #[test]
    fn no_starter_omits_starter_block_and_enabled_plugins() {
        let tmp = make_temp_dir("no-starter");
        let adaptor = Adaptor;
        let result = adaptor.apply(&tmp, true, "local-repo-plugins", &Real);
        assert!(result.is_ok_and(|v| v));

        let body = std::fs::read_to_string(tmp.join(".github/copilot-instructions.md"))
            .unwrap_or_default();
        assert!(body.contains("# Copilot Instructions"));
        assert!(body.contains("local-repo-plugins"));
        assert!(!body.contains("Default plugin"), "starter section must be omitted");
        assert!(!body.contains("starter-aipm-plugin"), "starter plugin must not be referenced");

        let settings = read_settings(&tmp);
        assert!(
            settings
                .get("extraKnownMarketplaces")
                .and_then(|e| e.get("local-repo-plugins"))
                .is_some(),
            "marketplace must be registered"
        );
        assert!(
            settings.get("enabledPlugins").is_none(),
            "enabledPlugins must not exist with no_starter"
        );

        cleanup(&tmp);
    }

    #[test]
    fn settings_json_merges_with_existing_content() {
        let tmp = make_temp_dir("merge-settings");
        let _ = std::fs::create_dir_all(tmp.join(".github/copilot"));
        let _ = std::fs::write(
            tmp.join(".github/copilot/settings.json"),
            b"{\"permissions\": {\"allow\": [\"Read\"]}}",
        );

        let adaptor = Adaptor;
        let result = adaptor.apply(&tmp, false, "local-repo-plugins", &Real);
        assert!(result.is_ok_and(|v| v));

        let settings = read_settings(&tmp);
        assert!(settings.get("permissions").is_some(), "existing keys must be preserved");
        assert!(
            settings
                .get("extraKnownMarketplaces")
                .and_then(|e| e.get("local-repo-plugins"))
                .is_some(),
            "marketplace must be added"
        );

        cleanup(&tmp);
    }

    /// Covers the `ep_changed` evaluation in `if mp_changed || ep_changed` (line 85):
    /// when the marketplace is already registered (`mp_changed = false`) but the
    /// starter plugin is not yet enabled (`ep_changed = true`), the short-circuit
    /// `||` must still evaluate `ep_changed` and write the updated settings.
    #[test]
    fn settings_ep_changed_only_writes_settings() {
        let tmp = make_temp_dir("ep-changed-only");
        let _ = std::fs::create_dir_all(tmp.join(".github/copilot"));
        // Pre-seed settings.json with the marketplace already registered
        // but WITHOUT the starter plugin enabled.
        let _ = std::fs::write(
            tmp.join(".github/copilot/settings.json"),
            br#"{"extraKnownMarketplaces":{"local-repo-plugins":{"source":{"source":"local","path":"./.ai"}}}}"#,
        );

        // Also pre-create copilot-instructions.md so we do not trigger
        // the instructions-write path.
        let _ = std::fs::create_dir_all(tmp.join(".github"));
        let _ =
            std::fs::write(tmp.join(".github/copilot-instructions.md"), b"existing instructions");

        let adaptor = Adaptor;
        let result = adaptor.apply(&tmp, false, "local-repo-plugins", &Real);
        assert!(result.is_ok_and(|v| v), "apply must return Ok(true) when only ep_changed");

        let settings = read_settings(&tmp);
        // Marketplace should still be there (unchanged).
        assert!(
            settings
                .get("extraKnownMarketplaces")
                .and_then(|e| e.get("local-repo-plugins"))
                .is_some(),
            "marketplace must remain registered"
        );
        // Starter plugin should now be enabled.
        assert!(
            settings
                .get("enabledPlugins")
                .and_then(|e| e.get("starter-aipm-plugin@local-repo-plugins"))
                .is_some(),
            "starter plugin must be enabled"
        );

        cleanup(&tmp);
    }

    #[test]
    fn settings_json_rejects_non_object_root() {
        let tmp = make_temp_dir("bad-json");
        let _ = std::fs::create_dir_all(tmp.join(".github/copilot"));
        let _ = std::fs::write(tmp.join(".github/copilot/settings.json"), b"[1,2,3]");

        let adaptor = Adaptor;
        let result = adaptor.apply(&tmp, false, "local-repo-plugins", &Real);
        assert!(
            result.is_err_and(|e| matches!(e, Error::JsonParse { .. })),
            "non-object root must produce JsonParse error"
        );

        cleanup(&tmp);
    }

    #[test]
    fn template_with_starter_includes_starter_block() {
        let body = generate_copilot_instructions_template(false, "my-marketplace");
        assert!(body.contains("## Default plugin"));
        assert!(body.contains("starter-aipm-plugin@my-marketplace"));
        assert!(body.contains("AIPM_MARKETPLACE: my-marketplace"));
    }

    #[test]
    fn template_no_starter_omits_starter_block() {
        let body = generate_copilot_instructions_template(true, "my-marketplace");
        assert!(!body.contains("## Default plugin"));
        assert!(!body.contains("starter-aipm-plugin"));
        assert!(body.contains("AIPM_MARKETPLACE: my-marketplace"));
    }

    #[test]
    fn template_snapshot_with_starter() {
        let body = generate_copilot_instructions_template(false, "local-repo-plugins");
        insta::assert_snapshot!(body);
    }

    #[test]
    fn template_snapshot_no_starter() {
        let body = generate_copilot_instructions_template(true, "local-repo-plugins");
        insta::assert_snapshot!(body);
    }

    /// Configurable Fs stub for testing error paths in `apply()` without
    /// touching the filesystem.
    struct TestFs {
        exists_result: bool,
        create_dir: fn() -> std::io::Result<()>,
        write: fn() -> std::io::Result<()>,
        read: fn() -> std::io::Result<String>,
    }

    impl TestFs {
        fn default_read() -> std::io::Result<String> {
            Err(std::io::Error::new(std::io::ErrorKind::NotFound, "not found"))
        }
    }

    impl crate::fs::Fs for TestFs {
        fn exists(&self, _: &Path) -> bool {
            self.exists_result
        }

        fn create_dir_all(&self, _: &Path) -> std::io::Result<()> {
            (self.create_dir)()
        }

        fn write_file(&self, _: &Path, _: &[u8]) -> std::io::Result<()> {
            (self.write)()
        }

        fn read_to_string(&self, _: &Path) -> std::io::Result<String> {
            (self.read)()
        }

        fn read_dir(&self, _: &Path) -> std::io::Result<Vec<crate::fs::DirEntry>> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn create_dir_failure_propagates_as_io_variant() {
        let fs = TestFs {
            exists_result: false,
            create_dir: || {
                Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "mkdir denied"))
            },
            write: || Ok(()),
            read: TestFs::default_read,
        };
        let adaptor = Adaptor;
        let result = adaptor.apply(Path::new("/tmp/aipm-test-fake"), false, "test", &fs);
        assert!(
            result.is_err_and(|e| matches!(e, Error::Io(_))),
            "create_dir_all failure should produce Error::Io"
        );
    }

    #[test]
    fn write_failure_propagates_as_io_variant() {
        let fs = TestFs {
            exists_result: false,
            create_dir: || Ok(()),
            write: || {
                Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "write denied"))
            },
            read: TestFs::default_read,
        };
        let adaptor = Adaptor;
        let result = adaptor.apply(Path::new("/tmp/aipm-test-fake"), false, "test", &fs);
        assert!(
            result.is_err_and(|e| matches!(e, Error::Io(_))),
            "write_file failure should produce Error::Io"
        );
    }

    #[test]
    fn settings_read_io_error_propagates() {
        let fs = TestFs {
            exists_result: true,
            create_dir: || Ok(()),
            write: || Ok(()),
            read: || Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "read denied")),
        };
        let adaptor = Adaptor;
        let result = adaptor.apply(Path::new("/tmp/aipm-test-fake"), false, "test", &fs);
        assert!(
            result.is_err_and(|e| matches!(e, Error::Io(_))),
            "read_to_string PermissionDenied should produce Error::Io"
        );
    }
}
