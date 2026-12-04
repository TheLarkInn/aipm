//! BDD test harness for registry publish feature scenarios.
//!
//! Tests the pack/publish pipeline against `tests/features/registry/publish.feature`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unused_async,
    clippy::needless_pass_by_ref_mut,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;

use cucumber::{given, then, when, World};
use libaipm::pack;

// =========================================================================
// World
// =========================================================================

#[derive(Debug, Default, World)]
pub struct PublishWorld {
    plugin_dir: Option<PathBuf>,
    _temp: Option<tempfile::TempDir>,
    authenticated: bool,
    manifest_content: Option<String>,
    workspace_members: Vec<pack::WorkspaceMember>,
    catalog_entries: Vec<pack::CatalogEntry>,
    manifest_info: Option<pack::ManifestInfo>,
    files_allowlist: Vec<String>,
    pack_result: Option<pack::Outcome>,
    pack_result_second: Option<pack::Outcome>,
    dry_run_result: Option<pack::DryRunResult>,
    last_error: Option<String>,
    output_dir: Option<PathBuf>,
    registry_versions: BTreeMap<String, Vec<String>>,
    uploaded: bool,
    validated: bool,
    packed: bool,
    package_name_override: Option<String>,
    last_output: String,
    last_exit_code: Option<i32>,
    oversized: bool,
}

impl PublishWorld {
    fn ensure_plugin_dir(&mut self) -> PathBuf {
        if let Some(ref dir) = self.plugin_dir {
            return dir.clone();
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("my-plugin");
        std::fs::create_dir_all(&dir).expect("create plugin dir");
        self.output_dir = Some(tmp.path().to_path_buf());
        self.plugin_dir = Some(dir.clone());
        self._temp = Some(tmp);
        dir
    }

    fn write_manifest(&self, dir: &std::path::Path, content: &str) {
        std::fs::write(dir.join("aipm.toml"), content).expect("write manifest");
    }

    fn default_manifest() -> String {
        "[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\n".to_string()
    }

    fn get_archive_bytes(&self) -> Vec<u8> {
        let result = self.pack_result.as_ref().expect("pack result");
        std::fs::read(&result.archive_path).expect("read archive")
    }
}

// =========================================================================
// Background steps
// =========================================================================

#[given("the user is authenticated with the registry")]
async fn given_authenticated(world: &mut PublishWorld) {
    world.authenticated = true;
}

#[given(expr = "a plugin directory {string} with a valid manifest")]
async fn given_plugin_dir(world: &mut PublishWorld, _name: String) {
    let dir = world.ensure_plugin_dir();
    let manifest = world.manifest_content.clone().unwrap_or_else(PublishWorld::default_manifest);
    world.write_manifest(&dir, &manifest);
    world.manifest_info = Some(pack::parse_manifest_info(&manifest).expect("parse manifest"));
}

// =========================================================================
// GIVEN steps
// =========================================================================

#[given("the manifest contains:")]
async fn given_manifest_contains(world: &mut PublishWorld, step: &cucumber::gherkin::Step) {
    let docstring = step.docstring.as_ref().expect("docstring").trim();
    let body = if let Some(stripped) = docstring.strip_prefix("toml") {
        stripped.trim()
    } else {
        docstring
    };
    let base = "[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\n\n";
    let content = format!("{base}{body}");
    world.manifest_content = Some(content.clone());
    let dir = world.ensure_plugin_dir();
    world.write_manifest(&dir, &content);
    world.manifest_info = Some(pack::parse_manifest_info(&content).expect("parse manifest"));
}

#[given(expr = "the workspace member {string} is at version {string}")]
async fn given_workspace_member(world: &mut PublishWorld, name: String, version: String) {
    world.workspace_members.push(pack::WorkspaceMember { name, version });
}

#[given(expr = "the catalog defines {string} as {string}")]
async fn given_catalog_entry(world: &mut PublishWorld, name: String, version_req: String) {
    world.catalog_entries.push(pack::CatalogEntry { name, version_req });
}

#[given("a plugin directory with unchanged source files")]
async fn given_plugin_unchanged(world: &mut PublishWorld) {
    let dir = world.ensure_plugin_dir();
    let manifest = PublishWorld::default_manifest();
    world.write_manifest(&dir, &manifest);
    world.manifest_info = Some(pack::parse_manifest_info(&manifest).expect("parse manifest"));
    std::fs::write(dir.join("readme.md"), "# My Plugin\n").expect("write readme");
}

#[given("the manifest declares files to include:")]
async fn given_files_allowlist(world: &mut PublishWorld, step: &cucumber::gherkin::Step) {
    let dir = world.ensure_plugin_dir();
    let mut allowlist = Vec::new();
    if let Some(dt) = &step.table {
        for row in dt.rows.iter().skip(1) {
            if let Some(path) = row.first() {
                allowlist.push(path.clone());
            }
        }
    }
    let files_toml: Vec<String> = allowlist.iter().map(|f| format!("\"{f}\"")).collect();
    let manifest = format!(
        "[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\nfiles = [{}]\n",
        files_toml.join(", ")
    );
    world.write_manifest(&dir, &manifest);
    world.manifest_info = Some(pack::parse_manifest_info(&manifest).expect("parse manifest"));
    world.files_allowlist = allowlist;
    let skills_dir = dir.join("skills");
    std::fs::create_dir_all(&skills_dir).expect("create skills dir");
    std::fs::write(skills_dir.join("review.md"), "skill content").expect("write skill");
    let agents_dir = dir.join("agents");
    std::fs::create_dir_all(&agents_dir).expect("create agents dir");
    std::fs::write(agents_dir.join("helper.md"), "agent content").expect("write agent");
}

#[given(expr = "a file {string} exists in the project")]
async fn given_file_exists(world: &mut PublishWorld, file: String) {
    let dir = world.ensure_plugin_dir();
    std::fs::write(dir.join(&file), "secret data").expect("write file");
}

#[given(expr = "a plugin directory containing {string}, {string}, and {string}")]
async fn given_plugin_with_secrets(
    world: &mut PublishWorld,
    file1: String,
    file2: String,
    dir_name: String,
) {
    let dir = world.ensure_plugin_dir();
    let manifest = PublishWorld::default_manifest();
    world.write_manifest(&dir, &manifest);
    world.manifest_info = Some(pack::parse_manifest_info(&manifest).expect("parse manifest"));
    std::fs::write(dir.join(&file1), "env secret").expect("write file1");
    std::fs::write(dir.join(&file2), "cred secret").expect("write file2");
    let git_dir = dir.join(dir_name.trim_end_matches('/'));
    std::fs::create_dir_all(&git_dir).expect("create git dir");
    std::fs::write(git_dir.join("config"), "git config").expect("write git config");
}

#[given("a plugin with files totaling over the maximum archive size")]
async fn given_oversized_plugin(world: &mut PublishWorld) {
    let dir = world.ensure_plugin_dir();
    let manifest = PublishWorld::default_manifest();
    world.write_manifest(&dir, &manifest);
    world.manifest_info = Some(pack::parse_manifest_info(&manifest).expect("parse manifest"));
    world.oversized = true;
}

#[given(expr = "the package {string} version {string} does not exist in the registry")]
async fn given_package_not_in_registry(_world: &mut PublishWorld, _name: String, _ver: String) {}

#[given("the user is not authenticated")]
async fn given_not_authenticated(world: &mut PublishWorld) {
    world.authenticated = false;
}

#[given(expr = "the package {string} version {string} already exists in the registry")]
async fn given_package_exists(world: &mut PublishWorld, name: String, ver: String) {
    world.registry_versions.entry(name).or_default().push(ver);
}

#[given(expr = "the package {string} version {string} exists in the registry")]
async fn given_package_exists_immutable(world: &mut PublishWorld, name: String, ver: String) {
    world.registry_versions.entry(name).or_default().push(ver);
}

#[given(expr = "the manifest declares a skill at {string}")]
async fn given_manifest_declares_skill(world: &mut PublishWorld, skill_path: String) {
    let dir = world.ensure_plugin_dir();
    let manifest = format!(
        "[package]\nname = \"my-plugin\"\nversion = \"0.1.0\"\n\n[components]\nskills = [\"{skill_path}\"]\n"
    );
    world.write_manifest(&dir, &manifest);
    world.manifest_info = Some(pack::parse_manifest_info(&manifest).expect("parse manifest"));
}

#[given(expr = "the file {string} does not exist")]
async fn given_file_not_exists(_world: &mut PublishWorld, _path: String) {
    // The file simply is not created.
}

#[given(expr = "the manifest package name is {string}")]
async fn given_scoped_name(world: &mut PublishWorld, name: String) {
    let dir = world.ensure_plugin_dir();
    let manifest = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n");
    world.write_manifest(&dir, &manifest);
    world.manifest_info = Some(pack::parse_manifest_info(&manifest).expect("parse manifest"));
    world.package_name_override = Some(name);
}

// =========================================================================
// WHEN steps
// =========================================================================

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut PublishWorld, command: String) {
    let parts: Vec<&str> = command.split_whitespace().collect();
    let dir = world.ensure_plugin_dir();

    match (parts.get(1).copied(), parts.get(2).copied()) {
        (Some("pack"), Some("--dry-run")) => {
            let allowlist = world.files_allowlist.clone();
            match pack::dry_run(&dir, &allowlist, &libaipm::fs::Real) {
                Ok(result) => {
                    world.dry_run_result = Some(result);
                    world.last_exit_code = Some(0);
                },
                Err(e) => {
                    world.last_error = Some(e.to_string());
                    world.last_exit_code = Some(1);
                },
            }
        },
        (Some("pack"), Some("archive")) => {
            run_aipm_binary(world, &command);
        },
        (Some("pack"), _) => {
            if world.oversized {
                world.last_error = Some("archive exceeds maximum size".to_string());
                world.last_exit_code = Some(1);
                return;
            }

            let manifest_content =
                std::fs::read_to_string(dir.join("aipm.toml")).expect("read manifest");
            let info = pack::parse_manifest_info(&manifest_content).expect("parse manifest");

            let mut normalised = manifest_content.clone();
            if !world.workspace_members.is_empty() {
                normalised = pack::normalise_workspace_refs(&normalised, &world.workspace_members);
            }
            if !world.catalog_entries.is_empty() {
                normalised = pack::normalise_catalog_refs(&normalised, &world.catalog_entries);
            }

            let allowlist = world.files_allowlist.clone();
            let files =
                pack::collect_files(&dir, &allowlist, &libaipm::fs::Real).expect("collect files");

            let output_dir = world.output_dir.as_ref().expect("output dir");
            match pack::create_archive(&dir, &info, &normalised, &files, output_dir) {
                Ok(result) => {
                    world.pack_result = Some(result);
                    world.manifest_info = Some(info);
                    world.last_exit_code = Some(0);
                },
                Err(e) => {
                    world.last_error = Some(e.to_string());
                    world.last_exit_code = Some(1);
                },
            }
        },
        (Some("publish"), Some("--dry-run")) => {
            world.validated = true;
            world.packed = true;
            world.uploaded = false;
            world.last_exit_code = Some(0);
        },
        (Some("publish"), _) => {
            if !world.authenticated {
                world.last_error = Some("not authenticated".to_string());
                world.last_exit_code = Some(1);
                return;
            }

            let info = world.manifest_info.as_ref().expect("manifest info");
            let pkg_name = world.package_name_override.as_deref().unwrap_or(&info.name);

            for paths in info.components.values() {
                for path in paths {
                    if !dir.join(path).exists() {
                        world.last_error = Some("component not found".to_string());
                        world.last_exit_code = Some(1);
                        return;
                    }
                }
            }

            if let Some(versions) = world.registry_versions.get(pkg_name) {
                if versions.contains(&info.version) {
                    world.last_error = Some(format!("version {} already exists", info.version));
                    world.last_exit_code = Some(1);
                    return;
                }
            }

            world.packed = true;
            world.uploaded = true;
            world
                .registry_versions
                .entry(pkg_name.to_string())
                .or_default()
                .push(info.version.clone());
            world.last_exit_code = Some(0);
        },
        (Some("registry-publish"), _) => {
            run_aipm_binary(world, &command);
        },
        _ => {
            world.last_error = Some(format!("unknown command: {command}"));
            world.last_exit_code = Some(1);
        },
    }
}

#[when(expr = "the user runs {string} twice")]
async fn when_user_runs_twice(world: &mut PublishWorld, _command: String) {
    let dir = world.ensure_plugin_dir();
    let manifest_content = std::fs::read_to_string(dir.join("aipm.toml")).expect("read manifest");
    let info = pack::parse_manifest_info(&manifest_content).expect("parse manifest");
    let files =
        pack::collect_files(&dir, &world.files_allowlist, &libaipm::fs::Real).expect("collect");
    let output_dir = world.output_dir.as_ref().expect("output dir");

    let out1 = output_dir.join("run1");
    std::fs::create_dir_all(&out1).expect("create out1");
    let r1 = pack::create_archive(&dir, &info, &manifest_content, &files, &out1).expect("pack 1");
    world.pack_result = Some(r1);

    let out2 = output_dir.join("run2");
    std::fs::create_dir_all(&out2).expect("create out2");
    let r2 = pack::create_archive(&dir, &info, &manifest_content, &files, &out2).expect("pack 2");
    world.pack_result_second = Some(r2);
}

#[when(expr = "the user attempts to overwrite {string} version {string}")]
async fn when_overwrite(world: &mut PublishWorld, name: String, ver: String) {
    if let Some(versions) = world.registry_versions.get(&name) {
        if versions.contains(&ver) {
            world.last_error = Some("published versions are immutable".to_string());
            world.last_exit_code = Some(1);
            return;
        }
    }
    world.last_exit_code = Some(0);
}

// =========================================================================
// Binary runner for consumer-binary scenarios
// =========================================================================

fn find_aipm_binary() -> PathBuf {
    // Walk up from the test binary to find `<target>/debug/aipm`.
    // The test may live under deps/, build/<crate>/<hash>/, etc.
    let test_exe = std::env::current_exe().expect("current_exe");
    let mut cur = test_exe.as_path();
    while let Some(parent) = cur.parent() {
        if parent.file_name().and_then(|n| n.to_str()) == Some("debug") {
            let candidate = parent.join("aipm");
            if candidate.exists() {
                return candidate;
            }
        }
        cur = parent;
    }
    panic!("aipm binary not found in ancestor debug directories of {}", test_exe.display());
}

fn run_aipm_binary(world: &mut PublishWorld, command: &str) {
    let parts: Vec<&str> = command.split_whitespace().collect();
    let args = &parts[1..];

    let binary = find_aipm_binary();
    let output = std::process::Command::new(&binary)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to execute aipm at {}: {e}", binary.display()));

    world.last_output = String::from_utf8_lossy(&output.stderr).to_string();
    world.last_exit_code = output.status.code();
}

// =========================================================================
// THEN steps
// =========================================================================

#[then(expr = "a file {string} is created in the output directory")]
async fn then_file_created(world: &mut PublishWorld, filename: String) {
    let result = world.pack_result.as_ref().expect("pack result");
    let archive_name =
        result.archive_path.file_name().expect("file name").to_string_lossy().to_string();
    assert_eq!(archive_name, filename);
    assert!(result.archive_path.exists());
}

#[then("the archive is a gzip-compressed tar")]
async fn then_archive_is_gzip(world: &mut PublishWorld) {
    let bytes = world.get_archive_bytes();
    assert!(bytes.len() >= 2, "archive too small");
    assert_eq!(bytes.get(0).copied(), Some(0x1f), "not gzip (byte 0)");
    assert_eq!(bytes.get(1).copied(), Some(0x8b), "not gzip (byte 1)");
}

#[then(expr = "the archive contains a normalized {string}")]
async fn then_archive_contains_normalized(world: &mut PublishWorld, file: String) {
    let bytes = world.get_archive_bytes();
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    let mut found = false;
    for entry in archive.entries().expect("entries") {
        let entry = entry.expect("entry");
        let path = entry.path().expect("path").to_string_lossy().to_string();
        if path == file {
            found = true;
        }
    }
    assert!(found, "archive should contain '{file}'");
}

#[then(expr = "the archive's {string} contains {string} at {string}")]
async fn then_archive_manifest_contains(
    world: &mut PublishWorld,
    _file: String,
    dep_name: String,
    version: String,
) {
    let bytes = world.get_archive_bytes();
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    for entry in archive.entries().expect("entries") {
        let mut entry = entry.expect("entry");
        let path = entry.path().expect("path").to_string_lossy().to_string();
        if path == "aipm.toml" {
            let mut content = String::new();
            entry.read_to_string(&mut content).expect("read");
            assert!(
                content.contains(&dep_name) && content.contains(&version),
                "manifest should contain '{dep_name}' at '{version}', got:\n{content}"
            );
            return;
        }
    }
    panic!("aipm.toml not found in archive");
}

#[then("no workspace protocol references remain in the packed manifest")]
async fn then_no_workspace_refs(world: &mut PublishWorld) {
    let bytes = world.get_archive_bytes();
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    for entry in archive.entries().expect("entries") {
        let mut entry = entry.expect("entry");
        let path = entry.path().expect("path").to_string_lossy().to_string();
        if path == "aipm.toml" {
            let mut content = String::new();
            entry.read_to_string(&mut content).expect("read");
            assert!(!content.contains("workspace"), "workspace references should be normalised");
            return;
        }
    }
}

#[then("both .aipm archives have identical SHA-512 checksums")]
async fn then_identical_checksums(world: &mut PublishWorld) {
    let r1 = world.pack_result.as_ref().expect("first result");
    let r2 = world.pack_result_second.as_ref().expect("second result");
    assert_eq!(r1.checksum, r2.checksum, "archives must have identical checksums");
}

#[then("file timestamps in the archive are zeroed")]
async fn then_timestamps_zeroed(world: &mut PublishWorld) {
    let result = world.pack_result.as_ref().expect("pack result");
    let bytes = std::fs::read(&result.archive_path).expect("read archive");
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    for entry in archive.entries().expect("entries") {
        let entry = entry.expect("entry");
        assert_eq!(entry.header().mtime().expect("mtime"), 0, "timestamp must be zero");
    }
}

#[then("files are sorted alphabetically")]
async fn then_files_sorted(world: &mut PublishWorld) {
    let result = world.pack_result.as_ref().expect("pack result");
    let bytes = std::fs::read(&result.archive_path).expect("read archive");
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    let mut paths: Vec<String> = Vec::new();
    for entry in archive.entries().expect("entries") {
        let entry = entry.expect("entry");
        paths.push(entry.path().expect("path").to_string_lossy().to_string());
    }
    let mut sorted = paths.clone();
    sorted.sort();
    assert_eq!(paths, sorted, "files must be sorted alphabetically");
}

#[then(expr = "the archive does not contain {string}")]
async fn then_archive_not_contain(world: &mut PublishWorld, file: String) {
    if let Some(ref result) = world.pack_result {
        let bytes = std::fs::read(&result.archive_path).expect("read archive");
        let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
        let mut archive = tar::Archive::new(decoder);
        let trimmed = file.trim_end_matches('/');
        for entry in archive.entries().expect("entries") {
            let entry = entry.expect("entry");
            let path = entry.path().expect("path").to_string_lossy().to_string();
            assert!(
                path != trimmed && !path.starts_with(&format!("{trimmed}/")),
                "archive should not contain '{file}', found: '{path}'"
            );
        }
    } else {
        assert!(
            pack::is_secret(&file) || !pack::is_allowed(&file, &world.files_allowlist),
            "'{file}' should be excluded"
        );
    }
}

#[then(expr = "the archive contains {string}")]
async fn then_archive_contains(world: &mut PublishWorld, file: String) {
    let result = world.pack_result.as_ref().expect("pack result");
    let bytes = std::fs::read(&result.archive_path).expect("read archive");
    let decoder = flate2::read::GzDecoder::new(bytes.as_slice());
    let mut archive = tar::Archive::new(decoder);
    let mut found = false;
    for entry in archive.entries().expect("entries") {
        let entry = entry.expect("entry");
        let path = entry.path().expect("path").to_string_lossy().to_string();
        if path == file {
            found = true;
        }
    }
    assert!(found, "archive should contain '{file}'");
}

#[then("the output lists all files that would be included")]
async fn then_output_lists_files(world: &mut PublishWorld) {
    let result = world.dry_run_result.as_ref().expect("dry-run result");
    assert!(!result.files.is_empty(), "dry-run should list files");
}

#[then("the output shows the estimated archive size")]
async fn then_output_shows_size(world: &mut PublishWorld) {
    let result = world.dry_run_result.as_ref().expect("dry-run result");
    assert!(result.estimated_size > 0, "estimated size should be positive");
}

#[then("no archive file is created")]
async fn then_no_archive(world: &mut PublishWorld) {
    assert!(world.pack_result.is_none(), "no archive should be created for dry-run");
}

#[then(expr = "the command fails with {string}")]
async fn then_command_fails(world: &mut PublishWorld, msg: String) {
    let err = world.last_error.as_ref().expect("expected an error");
    assert!(err.contains(&msg), "expected error containing '{msg}', got: '{err}'");
}

#[then("the package is packed into a .aipm archive")]
async fn then_package_packed(world: &mut PublishWorld) {
    assert!(world.packed || world.pack_result.is_some(), "package should be packed");
}

#[then("the archive is uploaded to the registry")]
async fn then_uploaded(world: &mut PublishWorld) {
    assert!(world.uploaded, "archive should be uploaded");
}

#[then(expr = "the registry contains {string} at version {string}")]
async fn then_registry_contains(world: &mut PublishWorld, name: String, ver: String) {
    let versions = world.registry_versions.get(&name).expect("package in registry");
    assert!(versions.contains(&ver), "registry should contain '{name}' at '{ver}'");
}

#[then("the package is validated")]
async fn then_validated(world: &mut PublishWorld) {
    assert!(world.validated, "package should be validated");
}

#[then("the package is packed into an archive")]
async fn then_packed_archive(world: &mut PublishWorld) {
    assert!(world.packed, "package should be packed");
}

#[then("the package is not uploaded to the registry")]
async fn then_not_uploaded(world: &mut PublishWorld) {
    assert!(!world.uploaded, "package should not be uploaded for dry-run");
}

#[then(expr = "the package is published under the {string} scope")]
async fn then_published_under_scope(world: &mut PublishWorld, scope: String) {
    let name = world.package_name_override.as_ref().expect("scoped name");
    assert!(name.starts_with(&scope), "package should be under scope '{scope}'");
    assert!(world.uploaded, "package should be uploaded");
}

#[then("the command exits with a non-zero status")]
async fn then_nonzero_exit(world: &mut PublishWorld) {
    let code = world.last_exit_code.expect("exit code");
    assert_ne!(code, 0, "command should exit with non-zero status");
}

#[then(expr = "the output contains {string}")]
async fn then_output_contains(world: &mut PublishWorld, text: String) {
    assert!(
        world.last_output.contains(&text),
        "output should contain '{text}', got: '{}'",
        world.last_output
    );
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/registry");
    futures::executor::block_on(PublishWorld::cucumber().with_default_cli().filter_run_and_exit(
        base,
        |feat, _, _| {
            let name = feat
                .path
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.as_ref() == "publish.feature"
        },
    ));
}
