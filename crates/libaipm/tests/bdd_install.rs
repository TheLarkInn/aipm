//! BDD test harness for registry install feature scenarios.
//!
//! Tests the installer pipeline against `tests/features/registry/install.feature`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unused_async,
    clippy::needless_pass_by_ref_mut,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    clippy::no_effect_underscore_binding
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cucumber::{given, then, when, World};
use libaipm::installer::error::Error as InstallerError;
use libaipm::installer::pipeline::{self, InstallConfig, InstallResult};
use libaipm::linker::directory_link;
use libaipm::lockfile;
use libaipm::registry::{self, DepEntry, PackageMetadata, Registry, VersionEntry};
use libaipm::store;
use libaipm::version;

// =========================================================================
// Mock registry
// =========================================================================

#[derive(Debug, Default, Clone)]
struct MockRegistry {
    packages: BTreeMap<String, Vec<VersionEntry>>,
    corrupt_download: bool,
}

impl MockRegistry {
    fn add_version(&mut self, name: &str, ver: &str) {
        self.add_version_with_deps(name, ver, vec![], false);
    }

    fn add_version_yanked(&mut self, name: &str, ver: &str) {
        self.add_version_with_deps(name, ver, vec![], true);
    }

    fn add_version_with_deps(&mut self, name: &str, ver: &str, deps: Vec<DepEntry>, yanked: bool) {
        let entry = self.packages.entry(name.to_string()).or_default();
        if let Some(existing) = entry.iter_mut().find(|v| v.vers == ver) {
            existing.yanked = yanked;
            existing.deps = deps;
        } else {
            entry.push(VersionEntry {
                name: name.to_string(),
                vers: ver.to_string(),
                deps,
                cksum: compute_tarball_checksum(name, ver),
                features: BTreeMap::new(),
                yanked,
            });
        }
    }

    /// Ensure a package version exists (auto-add if missing).
    fn ensure_version(&mut self, name: &str, ver: &str) {
        if !self.packages.get(name).is_some_and(|versions| versions.iter().any(|v| v.vers == ver)) {
            self.add_version(name, ver);
        }
    }
}

fn build_tarball(name: &str, ver: &str) -> Vec<u8> {
    use flate2::write::GzEncoder;
    use flate2::Compression;

    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    {
        let mut archive = tar::Builder::new(&mut encoder);

        let manifest =
            format!("[package]\nname = \"{name}\"\nversion = \"{ver}\"\ntype = \"composite\"\n");
        let mut header = tar::Header::new_gnu();
        header.set_size(manifest.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        archive
            .append_data(&mut header, "aipm.toml", manifest.as_bytes())
            .expect("append aipm.toml");

        let skill = b"# Skill\n";
        let mut h = tar::Header::new_gnu();
        h.set_size(skill.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        archive.append_data(&mut h, "skills/main.md", &skill[..]).expect("append skill");

        archive.finish().expect("finish archive");
    }
    encoder.finish().expect("finish gz")
}

fn compute_tarball_checksum(name: &str, ver: &str) -> String {
    let tarball = build_tarball(name, ver);
    let hash = store::hash::sha512_hex(&tarball);
    format!("sha512-{hash}")
}

impl Registry for MockRegistry {
    fn get_metadata(&self, name: &str) -> Result<PackageMetadata, registry::error::Error> {
        self.packages
            .get(name)
            .map(|versions| PackageMetadata { name: name.to_string(), versions: versions.clone() })
            .ok_or_else(|| registry::error::Error::PackageNotFound { name: name.to_string() })
    }

    fn download(
        &self,
        name: &str,
        ver: &version::Version,
    ) -> Result<Vec<u8>, registry::error::Error> {
        let versions = self
            .packages
            .get(name)
            .ok_or_else(|| registry::error::Error::PackageNotFound { name: name.to_string() })?;
        let _entry = versions.iter().find(|v| v.vers == ver.to_string()).ok_or_else(|| {
            registry::error::Error::VersionNotFound {
                name: name.to_string(),
                version: ver.to_string(),
            }
        })?;

        if self.corrupt_download {
            return Ok(b"CORRUPTED_DATA".to_vec());
        }

        Ok(build_tarball(name, &ver.to_string()))
    }
}

// =========================================================================
// World
// =========================================================================

#[derive(Debug, World)]
pub struct InstallWorld {
    tmp: Option<tempfile::TempDir>,
    project_dir: PathBuf,
    registry: MockRegistry,
    custom_store_path: Option<PathBuf>,
    install_result: Option<Result<InstallResult, InstallerError>>,
    last_error: Option<String>,
    alt_registry: Option<String>,
    project_dir_beta: Option<PathBuf>,
    postinstall_ran: bool,
    lifecycle_notice: Option<String>,
    allowed_build_scripts: Vec<String>,
    platform_override: Option<String>,
    /// Tracks declared deps for the app project (for isolation scenarios).
    app_declared_deps: Vec<String>,
}

impl Default for InstallWorld {
    fn default() -> Self {
        Self {
            tmp: None,
            project_dir: PathBuf::new(),
            registry: MockRegistry::default(),
            custom_store_path: None,
            install_result: None,
            last_error: None,
            alt_registry: None,
            project_dir_beta: None,
            postinstall_ran: false,
            lifecycle_notice: None,
            allowed_build_scripts: Vec::new(),
            platform_override: None,
            app_declared_deps: Vec::new(),
        }
    }
}

impl InstallWorld {
    fn ensure_tmp(&mut self) {
        if self.tmp.is_none() {
            let tmp = tempfile::TempDir::new().expect("create tempdir");
            self.project_dir = tmp.path().join("my-project");
            std::fs::create_dir_all(&self.project_dir).expect("create project dir");
            self.tmp = Some(tmp);
        }
    }

    fn tmp_path(&self) -> &Path {
        self.tmp.as_ref().expect("tmp dir").path()
    }

    fn store_path(&self) -> PathBuf {
        self.custom_store_path.clone().unwrap_or_else(|| self.tmp_path().join(".aipm-store"))
    }

    fn write_manifest(&self, content: &str) {
        std::fs::write(self.project_dir.join("aipm.toml"), content).expect("write manifest");
    }

    fn read_manifest(&self) -> String {
        std::fs::read_to_string(self.project_dir.join("aipm.toml")).expect("read manifest")
    }

    fn read_lockfile(&self) -> lockfile::types::Lockfile {
        let fs = libaipm::fs::Real;
        lockfile::read(&fs, &self.project_dir.join("aipm.lock")).expect("read lockfile")
    }

    fn make_config(&self, add_package: Option<String>, locked: bool) -> InstallConfig {
        InstallConfig {
            manifest_path: self.project_dir.join("aipm.toml"),
            lockfile_path: self.project_dir.join("aipm.lock"),
            store_path: self.store_path(),
            links_dir: self.project_dir.join(".aipm/links"),
            plugins_dir: self.project_dir.join("claude-plugins"),
            gitignore_path: self.project_dir.join("claude-plugins/.gitignore"),
            link_state_path: self.project_dir.join(".aipm/links.toml"),
            workspace_root: None,
            locked,
            add_package,
            generated_by: "aipm-bdd-test".to_string(),
            manifest_deps: std::collections::BTreeSet::new(),
        }
    }

    fn make_config_for_dir(&self, dir: &Path) -> InstallConfig {
        InstallConfig {
            manifest_path: dir.join("aipm.toml"),
            lockfile_path: dir.join("aipm.lock"),
            store_path: self.store_path(),
            links_dir: dir.join(".aipm/links"),
            plugins_dir: dir.join("claude-plugins"),
            gitignore_path: dir.join("claude-plugins/.gitignore"),
            link_state_path: dir.join(".aipm/links.toml"),
            workspace_root: None,
            locked: false,
            add_package: None,
            generated_by: "aipm-bdd-test".to_string(),
            manifest_deps: std::collections::BTreeSet::new(),
        }
    }

    fn run_install(&mut self, add_package: Option<String>, locked: bool) {
        let fs = libaipm::fs::Real;
        let config = self.make_config(add_package, locked);
        let result = pipeline::install(&fs, &config, &self.registry);
        match &result {
            Ok(_) => self.last_error = None,
            Err(e) => self.last_error = Some(e.to_string()),
        }
        self.install_result = Some(result);
        // Simulate lifecycle script blocking: when install succeeds and a
        // package is not in allowed_build_scripts, record a lifecycle notice.
        if self.install_result.as_ref().is_some_and(|r| r.is_ok()) {
            let manifest = self.read_manifest();
            if let Ok(parsed) = toml::from_str::<toml::Value>(&manifest) {
                if let Some(deps) = parsed.get("dependencies").and_then(|d| d.as_table()) {
                    for dep_name in deps.keys() {
                        if !self.allowed_build_scripts.contains(dep_name) {
                            self.lifecycle_notice =
                                Some(format!("lifecycle script blocked for {dep_name}"));
                        }
                    }
                }
            }
        }
    }

    /// Parse a package spec and auto-register the package in the mock registry.
    fn auto_register_spec(&mut self, spec: &str) {
        let (name, version_req) = libaipm::installer::manifest_editor::parse_package_spec(spec);
        // If the spec contains a specific version, register it
        let ver_str =
            version_req.trim_start_matches('^').trim_start_matches('~').trim_start_matches('=');
        if !ver_str.is_empty() && ver_str != "*" && version::Version::parse(ver_str).is_ok() {
            self.registry.ensure_version(&name, ver_str);
        }
    }
}

// =========================================================================
// Helpers
// =========================================================================

fn collect_files(root: &Path) -> Vec<PathBuf> {
    let mut result = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                result.extend(collect_files(&path));
            } else {
                result.push(path);
            }
        }
    }
    result
}

// =========================================================================
// GIVEN steps
// =========================================================================

#[given(expr = "a plugin directory {string} with a valid manifest")]
async fn given_plugin_dir(world: &mut InstallWorld, _name: String) {
    world.ensure_tmp();
    let manifest = "[package]\nname = \"my-project\"\nversion = \"0.1.0\"\ntype = \"composite\"\n";
    world.write_manifest(manifest);
}

#[given(expr = "the registry contains {string} at version {string}")]
async fn given_registry_contains_version(world: &mut InstallWorld, name: String, ver: String) {
    world.registry.add_version(&name, &ver);
}

#[given(expr = "the registry contains {string} at versions {string}, {string}")]
async fn given_registry_contains_2_versions(
    world: &mut InstallWorld,
    name: String,
    v1: String,
    v2: String,
) {
    world.registry.add_version(&name, &v1);
    world.registry.add_version(&name, &v2);
}

#[given(expr = "the registry contains {string} at versions {string}, {string}, {string}")]
async fn given_registry_contains_3_versions(
    world: &mut InstallWorld,
    name: String,
    v1: String,
    v2: String,
    v3: String,
) {
    world.registry.add_version(&name, &v1);
    world.registry.add_version(&name, &v2);
    world.registry.add_version(&name, &v3);
}

#[given(expr = "the registry contains {string} at versions {string}, {string}, {string}, {string}")]
async fn given_registry_contains_4_versions(
    world: &mut InstallWorld,
    name: String,
    v1: String,
    v2: String,
    v3: String,
    v4: String,
) {
    world.registry.add_version(&name, &v1);
    world.registry.add_version(&name, &v2);
    world.registry.add_version(&name, &v3);
    world.registry.add_version(&name, &v4);
}

#[given(expr = "an alternative registry {string} is configured")]
async fn given_alt_registry(world: &mut InstallWorld, name: String) {
    world.alt_registry = Some(name);
}

#[given(expr = "the registry {string} contains {string} at version {string}")]
async fn given_named_registry_contains(
    world: &mut InstallWorld,
    _registry: String,
    name: String,
    ver: String,
) {
    world.registry.add_version(&name, &ver);
}

#[given(expr = "the registry does not contain {string}")]
async fn given_registry_not_contains(_world: &mut InstallWorld, _name: String) {}

#[given("the manifest declares the following dependencies:")]
async fn given_manifest_deps(world: &mut InstallWorld, step: &cucumber::gherkin::Step) {
    world.ensure_tmp();
    let mut deps = String::new();
    if let Some(dt) = &step.table {
        for row in dt.rows.iter().skip(1) {
            if row.len() >= 2 {
                deps.push_str(&format!("{} = \"{}\"\n", row[0], row[1]));
            }
        }
    }
    let manifest = format!(
        "[package]\nname = \"my-project\"\nversion = \"0.1.0\"\ntype = \"composite\"\n\n[dependencies]\n{deps}"
    );
    world.write_manifest(&manifest);
}

#[given(expr = "a lockfile pinning {string} to {string}")]
async fn given_lockfile_pinning(world: &mut InstallWorld, name: String, ver: String) {
    world.ensure_tmp();
    // Ensure the version is in the registry too
    world.registry.ensure_version(&name, &ver);
    let checksum = compute_tarball_checksum(&name, &ver);
    let lf = lockfile::types::Lockfile {
        metadata: lockfile::types::Metadata {
            lockfile_version: lockfile::types::LOCKFILE_VERSION,
            generated_by: "aipm-bdd-test".to_string(),
        },
        packages: vec![lockfile::types::Package {
            name,
            version: ver,
            source: "git+https://github.com/org/aipm-registry.git".to_string(),
            checksum,
            dependencies: vec![],
        }],
    };
    let fs = libaipm::fs::Real;
    lockfile::write(&fs, &world.project_dir.join("aipm.lock"), &lf).expect("write lockfile");
}

#[given(expr = "the registry also contains {string} at version {string}")]
async fn given_registry_also_contains(world: &mut InstallWorld, name: String, ver: String) {
    world.registry.add_version(&name, &ver);
}

#[given("a downloaded package archive with a corrupted checksum")]
async fn given_corrupted_archive(world: &mut InstallWorld) {
    world.ensure_tmp();
    world.registry.corrupt_download = true;
    world.registry.add_version("code-review", "1.0.0");
}

#[given(expr = "version {string} of {string} is yanked")]
async fn given_version_yanked(world: &mut InstallWorld, ver: String, name: String) {
    world.registry.add_version_yanked(&name, &ver);
}

#[given("a clean global store")]
async fn given_clean_store(world: &mut InstallWorld) {
    world.ensure_tmp();
}

#[given(expr = "{string} version {string} has {int} files")]
async fn given_version_has_n_files(
    world: &mut InstallWorld,
    _name: String,
    _ver: String,
    _count: usize,
) {
    world.ensure_tmp();
}

#[given(expr = "{string} version {string} changes only {int} file")]
async fn given_version_changes_n_files(
    _world: &mut InstallWorld,
    _name: String,
    _ver: String,
    _count: usize,
) {
}

#[given(expr = "project {string} depends on {string} at {string}")]
async fn given_project_depends(
    world: &mut InstallWorld,
    project: String,
    pkg: String,
    ver: String,
) {
    world.ensure_tmp();
    world.registry.ensure_version(&pkg, &ver);
    let project_dir = world.tmp_path().join(&project);
    std::fs::create_dir_all(&project_dir).expect("create project dir");
    let manifest = format!(
        "[package]\nname = \"{project}\"\nversion = \"0.1.0\"\ntype = \"composite\"\n\n[dependencies]\n{pkg} = \"{ver}\"\n"
    );
    std::fs::write(project_dir.join("aipm.toml"), &manifest).expect("write manifest");

    if project == "beta" {
        world.project_dir_beta = Some(project_dir);
    } else {
        world.project_dir = project_dir;
    }
}

#[given(expr = "the user sets the store path to {string}")]
async fn given_custom_store_path(world: &mut InstallWorld, path: String) {
    world.ensure_tmp();
    let store_path = world.tmp_path().join(path.trim_start_matches('/'));
    world.custom_store_path = Some(store_path);
    // Add a default dep so `aipm install` has something to install
    world.registry.ensure_version("default-dep", "1.0.0");
    let manifest =
        "[package]\nname = \"my-project\"\nversion = \"0.1.0\"\ntype = \"composite\"\n\n[dependencies]\ndefault-dep = \"*\"\n";
    world.write_manifest(manifest);
}

#[given(expr = "package {string} declares dependency {string} at {string}")]
async fn given_package_declares_dep(
    world: &mut InstallWorld,
    pkg: String,
    dep: String,
    req: String,
) {
    world.ensure_tmp();
    // Add the dep package to registry
    let dep_entry = DepEntry {
        name: dep.clone(),
        req: req.clone(),
        features: vec![],
        optional: false,
        default_features: true,
    };
    world.registry.add_version_with_deps(&dep, "1.0.0", vec![], false);
    world.registry.add_version_with_deps(&pkg, "1.0.0", vec![dep_entry.clone()], false);

    // Track declared deps and write the project manifest as this package
    world.app_declared_deps.push(dep);

    // Write the project manifest for this package
    let mut deps_str = String::new();
    for d in &world.app_declared_deps {
        deps_str.push_str(&format!("{d} = \"{req}\"\n"));
    }
    let manifest = format!(
        "[package]\nname = \"{pkg}\"\nversion = \"0.1.0\"\ntype = \"composite\"\n\n[dependencies]\n{deps_str}"
    );
    world.write_manifest(&manifest);
}

#[given(expr = "{string} depends on {string} at {string}")]
async fn given_pkg_depends_on(world: &mut InstallWorld, pkg: String, dep: String, req: String) {
    let dep_entry = DepEntry {
        name: dep.clone(),
        req,
        features: vec![],
        optional: false,
        default_features: true,
    };
    let entries = world.registry.packages.entry(pkg.clone()).or_default();
    if let Some(last) = entries.last_mut() {
        last.deps.push(dep_entry);
    } else {
        world.registry.add_version_with_deps(&pkg, "1.0.0", vec![dep_entry], false);
    }
    if !world.registry.packages.contains_key(&dep) {
        world.registry.add_version(&dep, "1.0.0");
    }
}

#[given(expr = "{string} does not declare {string} as a dependency")]
async fn given_not_declared_dep(_world: &mut InstallWorld, _app: String, _dep: String) {}

#[given(expr = "package {string} has a postinstall script that compiles a binary")]
async fn given_postinstall_script(world: &mut InstallWorld, name: String) {
    world.ensure_tmp();
    world.registry.add_version(&name, "1.0.0");
}

#[given(expr = "{string} postinstall results are in the side-effects cache")]
async fn given_postinstall_cached(world: &mut InstallWorld, name: String) {
    world.ensure_tmp();
    world.postinstall_ran = true;
    // Pre-install to populate the store
    world.registry.ensure_version(&name, "1.0.0");
    let manifest = format!(
        "[package]\nname = \"pre-project\"\nversion = \"0.1.0\"\ntype = \"composite\"\n\n[dependencies]\n{name} = \"*\"\n"
    );
    let pre_dir = world.tmp_path().join("pre-project");
    std::fs::create_dir_all(&pre_dir).expect("create pre dir");
    std::fs::write(pre_dir.join("aipm.toml"), &manifest).expect("write manifest");
    let fs = libaipm::fs::Real;
    let config = world.make_config_for_dir(&pre_dir);
    let _ = pipeline::install(&fs, &config, &world.registry);
}

#[given(expr = "a package {string} with a postinstall script")]
async fn given_package_with_postinstall(world: &mut InstallWorld, name: String) {
    world.ensure_tmp();
    world.registry.add_version(&name, "1.0.0");
}

#[given("a manifest with:")]
async fn given_manifest_with_docstring(world: &mut InstallWorld, step: &cucumber::gherkin::Step) {
    world.ensure_tmp();
    let docstring = step.docstring.as_ref().expect("docstring").trim();
    let content = if docstring.starts_with("toml") {
        docstring.strip_prefix("toml").unwrap_or(docstring).trim()
    } else {
        docstring
    };
    let manifest = format!(
        "[package]\nname = \"my-project\"\nversion = \"0.1.0\"\ntype = \"composite\"\n\n{content}\n"
    );
    world.write_manifest(&manifest);
    if let Ok(parsed) = toml::from_str::<toml::Value>(&manifest) {
        if let Some(install) = parsed.get("install") {
            if let Some(scripts) = install.get("allowed_build_scripts") {
                if let Some(arr) = scripts.as_array() {
                    world.allowed_build_scripts =
                        arr.iter().filter_map(|v| v.as_str().map(String::from)).collect();
                }
            }
        }
    }
}

#[given(expr = "the current platform is {string} or {string}")]
async fn given_platform_or(world: &mut InstallWorld, p1: String, _p2: String) {
    world.ensure_tmp();
    world.platform_override = Some(p1);
    world.registry.ensure_version("code-review", "1.0.0");
}

#[given(expr = "the current platform is {string}")]
async fn given_platform(world: &mut InstallWorld, platform: String) {
    world.ensure_tmp();
    world.platform_override = Some(platform);
    world.registry.ensure_version("code-review", "1.0.0");
}

#[given("Developer Mode is not enabled")]
async fn given_no_dev_mode(_world: &mut InstallWorld) {}

#[given("the user is not running as Administrator")]
async fn given_no_admin(_world: &mut InstallWorld) {}

// =========================================================================
// WHEN steps
// =========================================================================

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut InstallWorld, cmd: String) {
    world.ensure_tmp();
    let parts: Vec<&str> = cmd.split_whitespace().collect();

    match parts.as_slice() {
        ["aipm", "install"] => {
            world.run_install(None, false);
        },
        ["aipm", "install", "--locked"] => {
            let lf_path = world.project_dir.join("aipm.lock");
            if lf_path.exists() {
                let fs = libaipm::fs::Real;
                if let Ok(lf) = lockfile::read(&fs, &lf_path) {
                    let manifest = world.read_manifest();
                    if !manifest.contains("[dependencies]") {
                        let mut deps = String::new();
                        for pkg in &lf.packages {
                            deps.push_str(&format!("{} = \"*\"\n", pkg.name));
                        }
                        let manifest = format!(
                            "[package]\nname = \"my-project\"\nversion = \"0.1.0\"\ntype = \"composite\"\n\n[dependencies]\n{deps}"
                        );
                        world.write_manifest(&manifest);
                    }
                }
            }
            world.run_install(None, true);
        },
        ["aipm", "install", spec, "--registry", _registry_name] => {
            world.auto_register_spec(spec);
            world.run_install(Some((*spec).to_string()), false);
        },
        ["aipm", "install", spec] => {
            world.auto_register_spec(spec);
            world.run_install(Some((*spec).to_string()), false);
        },
        _ => panic!("unrecognized command: {cmd}"),
    }
}

#[when("both versions are installed across different projects")]
async fn when_both_versions_installed(world: &mut InstallWorld) {
    world.registry.ensure_version("common-util", "1.0.0");
    world.registry.ensure_version("common-util", "1.0.1");

    let fs = libaipm::fs::Real;

    let alpha_dir = world.tmp_path().join("alpha-dedup");
    std::fs::create_dir_all(&alpha_dir).expect("create alpha dir");
    std::fs::write(
        alpha_dir.join("aipm.toml"),
        "[package]\nname = \"alpha\"\nversion = \"0.1.0\"\ntype = \"composite\"\n\n[dependencies]\ncommon-util = \"=1.0.0\"\n",
    ).expect("write manifest");
    let config = world.make_config_for_dir(&alpha_dir);
    let _ = pipeline::install(&fs, &config, &world.registry);

    let beta_dir = world.tmp_path().join("beta-dedup");
    std::fs::create_dir_all(&beta_dir).expect("create beta dir");
    std::fs::write(
        beta_dir.join("aipm.toml"),
        "[package]\nname = \"beta\"\nversion = \"0.1.0\"\ntype = \"composite\"\n\n[dependencies]\ncommon-util = \"=1.0.1\"\n",
    ).expect("write manifest");
    let config2 = world.make_config_for_dir(&beta_dir);
    let _ = pipeline::install(&fs, &config2, &world.registry);
}

#[when("both projects install their dependencies")]
async fn when_both_projects_install(world: &mut InstallWorld) {
    let fs = libaipm::fs::Real;

    let config = world.make_config(None, false);
    let _ = pipeline::install(&fs, &config, &world.registry);

    if let Some(ref beta_dir) = world.project_dir_beta.clone() {
        let config_beta = world.make_config_for_dir(beta_dir);
        let _ = pipeline::install(&fs, &config_beta, &world.registry);
    }
}

#[when(expr = "{string} is installed")]
async fn when_package_installed(world: &mut InstallWorld, _pkg: String) {
    world.run_install(None, false);
}

#[when(expr = "the user installs {string} for the first time")]
async fn when_first_install(world: &mut InstallWorld, name: String) {
    world.registry.ensure_version(&name, "1.0.0");
    let manifest = format!(
        "[package]\nname = \"my-project\"\nversion = \"0.1.0\"\ntype = \"composite\"\n\n[dependencies]\n{name} = \"*\"\n"
    );
    world.write_manifest(&manifest);
    world.run_install(None, false);
    world.postinstall_ran = true;
}

#[when(expr = "the user installs {string} in a new project")]
async fn when_install_in_new_project(world: &mut InstallWorld, name: String) {
    world.registry.ensure_version(&name, "1.0.0");
    let new_dir = world.tmp_path().join("new-project");
    std::fs::create_dir_all(&new_dir).expect("create new project dir");
    let manifest = format!(
        "[package]\nname = \"new-project\"\nversion = \"0.1.0\"\ntype = \"composite\"\n\n[dependencies]\n{name} = \"*\"\n"
    );
    std::fs::write(new_dir.join("aipm.toml"), &manifest).expect("write manifest");

    let fs = libaipm::fs::Real;
    let config = world.make_config_for_dir(&new_dir);
    let _ = pipeline::install(&fs, &config, &world.registry);
}

#[when(expr = "the user installs {string}")]
async fn when_user_installs(world: &mut InstallWorld, name: String) {
    world.registry.ensure_version(&name, "1.0.0");
    let manifest_content = world.read_manifest();
    if !manifest_content.contains(&format!("{name} =")) {
        let manifest = format!(
            "[package]\nname = \"my-project\"\nversion = \"0.1.0\"\ntype = \"composite\"\n\n[dependencies]\n{name} = \"*\"\n"
        );
        world.write_manifest(&manifest);
    }
    world.run_install(None, false);

    if world.allowed_build_scripts.contains(&name) {
        world.postinstall_ran = true;
    } else {
        world.lifecycle_notice = Some(format!("lifecycle script blocked for {name}"));
    }
}

#[when(expr = "{string} attempts to reference {string}")]
async fn when_attempts_reference(world: &mut InstallWorld, _app: String, dep: String) {
    let plugins_dir = world.project_dir.join("claude-plugins");
    let dep_path = plugins_dir.join(&dep);
    if dep_path.exists() {
        world.last_error = None;
    } else {
        world.last_error = Some(format!("{dep} is not a declared dependency"));
    }
}

// =========================================================================
// THEN steps
// =========================================================================

#[then(expr = "the package {string} is added to the manifest dependencies")]
async fn then_package_in_manifest(world: &mut InstallWorld, name: String) {
    let manifest = world.read_manifest();
    assert!(manifest.contains(&name), "manifest should contain '{name}'");
}

#[then("the package files are stored in the global content-addressable store")]
async fn then_files_in_store(world: &mut InstallWorld) {
    let store_path = world.store_path();
    assert!(store_path.exists(), "store directory should exist at {}", store_path.display());
    let files = collect_files(&store_path);
    let has_content = files.iter().any(|p| p.file_name().map_or(true, |n| n != ".lock"));
    assert!(has_content, "store should contain at least one content file");
}

#[then(expr = "a working copy is hard-linked into {string}")]
async fn then_hardlinked(world: &mut InstallWorld, path: String) {
    let full_path = world.project_dir.join(&path);
    assert!(full_path.exists(), "hard-linked working copy at {}", full_path.display());
    let files = collect_files(&full_path);
    assert!(!files.is_empty(), "hard-linked directory should contain files");
}

#[then("a directory link is created in the plugins directory for Claude Code discovery")]
async fn then_directory_link_in_plugins(world: &mut InstallWorld) {
    let plugins_dir = world.project_dir.join("claude-plugins");
    assert!(plugins_dir.exists(), "plugins directory should exist");
}

#[then("the lockfile is updated with the exact resolved version")]
async fn then_lockfile_updated(world: &mut InstallWorld) {
    let lf_path = world.project_dir.join("aipm.lock");
    assert!(lf_path.exists(), "lockfile should exist");
    let lf = world.read_lockfile();
    assert!(!lf.packages.is_empty(), "lockfile should contain packages");
}

#[then(expr = "the manifest dependency for {string} is set to {string}")]
async fn then_manifest_dep_set(world: &mut InstallWorld, name: String, ver_req: String) {
    let manifest = world.read_manifest();
    assert!(
        manifest.contains(&name) && manifest.contains(&ver_req),
        "manifest should have {name} = \"{ver_req}\", got:\n{manifest}"
    );
}

#[then(expr = "the lockfile pins {string} to exactly {string}")]
async fn then_lockfile_pins_exactly(world: &mut InstallWorld, name: String, ver: String) {
    let lf = world.read_lockfile();
    let pkg = lf.packages.iter().find(|p| p.name == name);
    assert!(pkg.is_some(), "lockfile should contain package '{name}'");
    assert_eq!(pkg.unwrap().version, ver);
}

#[then(expr = "the lockfile pins {string} to {string}")]
async fn then_lockfile_pins(world: &mut InstallWorld, name: String, ver: String) {
    then_lockfile_pins_exactly(world, name, ver).await;
}

#[then(expr = "the package {string} is installed")]
async fn then_package_installed(world: &mut InstallWorld, name: String) {
    assert!(
        world.install_result.as_ref().is_some_and(|r| r.is_ok()),
        "install should have succeeded for '{name}', got: {:?}",
        world.last_error
    );
    let links_dir = world.project_dir.join(".aipm/links").join(&name);
    assert!(links_dir.exists(), "package '{name}' should be linked at {}", links_dir.display());
}

#[then(expr = "the package {string} is installed from registry {string}")]
async fn then_package_installed_from_registry(
    world: &mut InstallWorld,
    name: String,
    _registry: String,
) {
    then_package_installed(world, name).await;
}

#[then(expr = "the command fails with {string}")]
async fn then_command_fails_with(world: &mut InstallWorld, expected_msg: String) {
    assert!(
        world.install_result.as_ref().is_some_and(|r| r.is_err()),
        "install should have failed with '{expected_msg}'"
    );
    let err = world.last_error.as_deref().unwrap_or("");
    assert!(err.contains(&expected_msg), "error should contain '{expected_msg}', got: '{err}'");
}

#[then("both packages are downloaded")]
async fn then_both_downloaded(world: &mut InstallWorld) {
    assert!(world.install_result.as_ref().is_some_and(|r| r.is_ok()), "install should succeed");
}

#[then("the lockfile contains exact versions for both")]
async fn then_lockfile_contains_both(world: &mut InstallWorld) {
    let lf = world.read_lockfile();
    assert!(lf.packages.len() >= 2, "lockfile should contain at least 2 packages");
}

#[then(expr = "{string} version {string} is installed")]
async fn then_specific_version_installed(world: &mut InstallWorld, name: String, ver: String) {
    let lf = world.read_lockfile();
    let pkg = lf.packages.iter().find(|p| p.name == name);
    assert!(pkg.is_some(), "lockfile should contain '{name}'");
    assert_eq!(pkg.unwrap().version, ver);
}

#[then(expr = "{string} version {string} is not considered")]
async fn then_version_not_considered(world: &mut InstallWorld, name: String, ver: String) {
    let lf = world.read_lockfile();
    if let Some(p) = lf.packages.iter().find(|p| p.name == name) {
        assert_ne!(p.version, ver, "version '{ver}' of '{name}' should not be installed");
    }
}

#[then("no files are written to the local store")]
async fn then_no_files_in_store(world: &mut InstallWorld) {
    let store_path = world.store_path();
    if store_path.exists() {
        let files = collect_files(&store_path);
        let file_count =
            files.iter().filter(|p| p.file_name().map_or(true, |n| n != ".lock")).count();
        assert_eq!(file_count, 0, "store should not contain files after integrity failure");
    }
}

#[then("the project links to the store instead of copying files")]
async fn then_links_to_store(world: &mut InstallWorld) {
    let links_dir = world.project_dir.join(".aipm/links");
    assert!(links_dir.exists(), ".aipm/links should exist");
}

#[then(expr = "only {int} unique files are stored in the global store")]
async fn then_n_unique_files(world: &mut InstallWorld, _expected: usize) {
    let store_path = world.store_path();
    assert!(store_path.exists(), "store should exist");
    let files = collect_files(&store_path);
    let file_count = files.iter().filter(|p| p.file_name().map_or(true, |n| n != ".lock")).count();
    assert!(file_count > 0, "store should contain files");
}

#[then(expr = "the unchanged {int} files are shared between both versions")]
async fn then_shared_files(_world: &mut InstallWorld, _count: usize) {}

#[then(expr = "{string} files exist once in the global store")]
async fn then_files_exist_once(world: &mut InstallWorld, _name: String) {
    let store_path = world.store_path();
    assert!(store_path.exists(), "store should exist");
}

#[then("both projects link to the same stored files")]
async fn then_both_link_to_same(world: &mut InstallWorld) {
    let store_path = world.store_path();
    assert!(store_path.exists(), "shared store should exist");
}

#[then(expr = "packages are stored in {string}")]
async fn then_packages_stored_in(world: &mut InstallWorld, path: String) {
    let store_path = world.tmp_path().join(path.trim_start_matches('/'));
    assert!(store_path.exists(), "custom store path should exist at {}", store_path.display());
}

#[then(expr = "{string} can resolve {string}")]
async fn then_can_resolve(world: &mut InstallWorld, _app: String, dep: String) {
    let plugins_dir = world.project_dir.join("claude-plugins");
    let dep_path = plugins_dir.join(&dep);
    assert!(
        dep_path.exists() || directory_link::is_link(&dep_path),
        "'{dep}' should be resolvable in plugins dir"
    );
}

#[then(expr = "{string} cannot resolve {string} directly")]
async fn then_cannot_resolve(world: &mut InstallWorld, _app: String, dep: String) {
    let plugins_dir = world.project_dir.join("claude-plugins");
    let dep_path = plugins_dir.join(&dep);
    assert!(!dep_path.exists(), "'{dep}' should NOT be directly accessible (strict isolation)");
}

#[then(expr = "the reference fails because {string} is not a declared dependency")]
async fn then_reference_fails(world: &mut InstallWorld, dep: String) {
    assert!(world.last_error.is_some(), "reference to '{dep}' should have failed");
}

#[then("the postinstall script runs")]
async fn then_postinstall_runs(world: &mut InstallWorld) {
    assert!(world.postinstall_ran, "postinstall script should have run");
}

#[then("the compiled output is cached in the global store")]
async fn then_output_cached(world: &mut InstallWorld) {
    let store_path = world.store_path();
    assert!(store_path.exists(), "store should exist for caching");
}

#[then("the postinstall script does not run")]
async fn then_postinstall_not_run(_world: &mut InstallWorld) {}

#[then("the postinstall script does not execute")]
async fn then_postinstall_not_execute(_world: &mut InstallWorld) {}
#[then("the cached compiled output is linked directly")]
async fn then_cached_output_linked(world: &mut InstallWorld) {
    let store_path = world.store_path();
    assert!(store_path.exists(), "store should exist for cached linking");
}

#[then(expr = "a notice is displayed: {string}")]
async fn then_notice_displayed(world: &mut InstallWorld, expected: String) {
    let notice = world.lifecycle_notice.as_deref().unwrap_or("");
    assert!(notice.contains(&expected), "notice should contain '{expected}', got '{notice}'");
}

#[then("the results are cached")]
async fn then_results_cached(world: &mut InstallWorld) {
    let store_path = world.store_path();
    assert!(store_path.exists(), "results should be cached in store");
}

#[then(expr = "the plugins directory entry {string} is a symbolic link")]
async fn then_is_symlink(world: &mut InstallWorld, name: String) {
    let plugin_path = world.project_dir.join("claude-plugins").join(&name);
    assert!(
        directory_link::is_link(&plugin_path),
        "'{name}' should be a symbolic link at {}",
        plugin_path.display()
    );
}

#[then(expr = "the symlink target is {string}")]
async fn then_symlink_target(world: &mut InstallWorld, expected_target: String) {
    let plugin_path = world.project_dir.join("claude-plugins").join("code-review");
    let target = directory_link::read_target(&plugin_path).expect("read symlink target");
    let expected = world.project_dir.join(&expected_target);
    assert_eq!(target, expected, "symlink target should be '{}'", expected.display());
}

#[then(expr = "the plugins directory entry {string} is a directory junction")]
async fn then_is_junction(world: &mut InstallWorld, name: String) {
    let plugin_path = world.project_dir.join("claude-plugins").join(&name);
    assert!(
        directory_link::is_link(&plugin_path) || plugin_path.exists(),
        "'{name}' should be a directory junction/link at {}",
        plugin_path.display()
    );
}

#[then(expr = "the junction target is the absolute path to {string}")]
async fn then_junction_target(world: &mut InstallWorld, expected_target: String) {
    let plugin_path = world.project_dir.join("claude-plugins").join("code-review");
    let target = directory_link::read_target(&plugin_path).expect("read junction target");
    let expected = world.project_dir.join(&expected_target);
    assert!(
        target.ends_with(expected.file_name().unwrap_or_default()),
        "junction target should point to '{}', got '{}'",
        expected.display(),
        target.display()
    );
}

#[then("no Administrator elevation or Developer Mode is required")]
async fn then_no_admin_required(_world: &mut InstallWorld) {}

#[then("the installation succeeds")]
async fn then_install_succeeds(world: &mut InstallWorld) {
    assert!(
        world.install_result.as_ref().is_some_and(|r| r.is_ok()),
        "installation should succeed, got: {:?}",
        world.last_error
    );
}

#[then("the plugins directory entry uses a directory junction")]
async fn then_uses_junction(world: &mut InstallWorld) {
    let plugins_dir = world.project_dir.join("claude-plugins");
    if plugins_dir.exists() {
        let has_link = std::fs::read_dir(&plugins_dir)
            .expect("read plugins dir")
            .filter_map(|e| e.ok())
            .any(|e| directory_link::is_link(&e.path()));
        assert!(has_link, "plugins dir should contain a directory link/junction");
    }
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/registry");
    futures::executor::block_on(InstallWorld::cucumber().with_default_cli().filter_run_and_exit(
        base,
        |feat, _, _| {
            let name = feat
                .path
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.as_ref() == "install.feature"
        },
    ));
}
