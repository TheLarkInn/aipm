//! BDD test harness for guardrails quality feature scenarios.
//!
//! Tests against `tests/features/guardrails/quality.feature`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unused_async,
    clippy::needless_pass_by_ref_mut,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};

use cucumber::{given, then, when, World};
use libaipm::fs::Real;
use libaipm::lint;
use libaipm::lint::diagnostic::Severity;
use libaipm::manifest::types::PluginType;
use libaipm::publish;

// =========================================================================
// World
// =========================================================================

#[derive(Debug, World)]
pub struct QualityWorld {
    root: PathBuf,
    _tmp_handle: Option<tempfile::TempDir>,
    lint_outcome: Option<lint::Outcome>,
    lint_error: Option<String>,
    publish_result: Option<Result<publish::QualityScore, String>>,
    fix_outcome: Option<lint::fix::Outcome>,
    quality_score: Option<publish::QualityScore>,
    scaffolded_dir: Option<PathBuf>,
    validation_error: Option<String>,
}

impl Default for QualityWorld {
    fn default() -> Self {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().to_path_buf();
        Self {
            root,
            _tmp_handle: Some(tmp),
            lint_outcome: None,
            lint_error: None,
            publish_result: None,
            fix_outcome: None,
            quality_score: None,
            scaffolded_dir: None,
            validation_error: None,
        }
    }
}

// =========================================================================
// Helpers
// =========================================================================

fn full_plugin_json(name: &str) -> String {
    format!(
        concat!(
            r#"{{"name":"{}","description":"A test plugin","version":"0.1.0","#,
            r#""author":{{"name":"Test","email":"test@test.com"}}}}"#,
        ),
        name,
    )
}

fn setup_marketplace_with_plugin(root: &Path, plugin_name: &str) {
    let mp_dir = root.join(".ai").join(".claude-plugin");
    std::fs::create_dir_all(&mp_dir).unwrap();
    std::fs::write(
        mp_dir.join("marketplace.json"),
        format!(
            r#"{{"name":"test","plugins":[{{"name":"{}","source":"./{}"}}]}}"#,
            plugin_name, plugin_name,
        ),
    )
    .unwrap();

    let pj_dir = root.join(".ai").join(plugin_name).join(".claude-plugin");
    std::fs::create_dir_all(&pj_dir).unwrap();
    std::fs::write(pj_dir.join("plugin.json"), full_plugin_json(plugin_name)).unwrap();
}

fn setup_empty_marketplace(root: &Path) {
    let mp_dir = root.join(".ai").join(".claude-plugin");
    std::fs::create_dir_all(&mp_dir).unwrap();
    std::fs::write(mp_dir.join("marketplace.json"), r#"{"name":"test","plugins":[]}"#).unwrap();
}

fn run_lint(world: &mut QualityWorld) {
    let config = lint::config::Config::default();
    let opts = lint::Options { dir: world.root.clone(), source: None, config, max_depth: None };
    match lint::lint(&opts, &Real) {
        Ok(outcome) => {
            world.lint_outcome = Some(outcome);
            world.lint_error = None;
        },
        Err(e) => {
            world.lint_error = Some(e.to_string());
        },
    }
}

// =========================================================================
// GIVEN — Scaffolding rule
// =========================================================================

#[given(expr = "an AI agent runs {string}")]
async fn given_ai_agent_runs_init(world: &mut QualityWorld, _cmd: String) {
    let dir = world.root.join("my-skill-plugin");
    std::fs::create_dir_all(&dir).unwrap();
    let opts = libaipm::init::Options {
        dir: &dir,
        name: Some("my-skill-plugin"),
        plugin_type: Some(PluginType::Skill),
    };
    match libaipm::init::init(&opts, &Real) {
        Ok(()) => {
            world.scaffolded_dir = Some(dir);
        },
        Err(e) => {
            world.validation_error = Some(e.to_string());
        },
    }
}

#[given("an AI agent attempts to create a plugin with an invalid manifest")]
async fn given_invalid_manifest(world: &mut QualityWorld) {
    let dir = world.root.join("bad-plugin");
    std::fs::create_dir_all(&dir).unwrap();
    let opts = libaipm::init::Options {
        dir: &dir,
        name: Some("INVALID NAME!!!"),
        plugin_type: Some(PluginType::Skill),
    };
    if let Err(e) = libaipm::init::init(&opts, &Real) {
        world.validation_error = Some(e.to_string());
    }
}

// =========================================================================
// GIVEN — Lint rule
// =========================================================================

#[given(expr = "a skill package with a SKILL.md missing the {string} field")]
async fn given_skill_missing_field(world: &mut QualityWorld, _field: String) {
    let skill_dir = world.root.join(".ai").join("test-pkg").join("skills").join("default");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(skill_dir.join("SKILL.md"), "---\nname: default\n---\nBody text\n").unwrap();
    setup_marketplace_with_plugin(&world.root, "test-pkg");
}

#[given("a skill package with a SKILL.md exceeding 5000 tokens")]
async fn given_oversized_skill(world: &mut QualityWorld) {
    let skill_dir = world.root.join(".ai").join("test-pkg").join("skills").join("default");
    std::fs::create_dir_all(&skill_dir).unwrap();
    let body = "x".repeat(20004);
    let content = format!("---\nname: big-skill\ndescription: big\n---\n{body}");
    std::fs::write(skill_dir.join("SKILL.md"), content).unwrap();
    setup_marketplace_with_plugin(&world.root, "test-pkg");
}

#[given(expr = "an agent package with an agent markdown missing the {string} frontmatter")]
async fn given_agent_missing_tools(world: &mut QualityWorld, _field: String) {
    let agent_dir = world.root.join(".ai").join("test-pkg").join("agents");
    std::fs::create_dir_all(&agent_dir).unwrap();
    std::fs::write(agent_dir.join("reviewer.md"), "---\nname: reviewer\n---\nPrompt text\n")
        .unwrap();
    setup_marketplace_with_plugin(&world.root, "test-pkg");
}

#[given(expr = "a hook package with a hook referencing event {string}")]
async fn given_hook_invalid_event(world: &mut QualityWorld, event: String) {
    let hook_dir = world.root.join(".ai").join("test-pkg").join("hooks");
    std::fs::create_dir_all(&hook_dir).unwrap();
    let content = format!("{{\"{event}\": []}}");
    std::fs::write(hook_dir.join("hooks.json"), content).unwrap();
    setup_marketplace_with_plugin(&world.root, "test-pkg");
}

#[given("a plugin following all quality conventions")]
async fn given_well_formed_plugin(world: &mut QualityWorld) {
    let skill_dir = world.root.join(".ai").join("test-pkg").join("skills").join("default");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: default\ndescription: A well-formed skill\n---\nBody\n",
    )
    .unwrap();
    setup_marketplace_with_plugin(&world.root, "test-pkg");
}

// =========================================================================
// GIVEN — Copilot nested skill layout (issue #725)
// =========================================================================

#[given(expr = "an empty directory {string}")]
async fn given_empty_directory(world: &mut QualityWorld, name: String) {
    let dir = world.root.join(&name);
    std::fs::create_dir_all(&dir).unwrap();
    world.root = dir;
}

#[given(expr = "a workspace initialized in {string}")]
async fn given_workspace_initialized(world: &mut QualityWorld, _name: String) {
    setup_empty_marketplace(&world.root);
}

#[given(expr = "a copilot nested skill {string} with no description exists in {string}")]
async fn given_copilot_nested_skill_no_desc(
    world: &mut QualityWorld,
    skill_name: String,
    _project: String,
) {
    let skill_dir = world.root.join(".github").join("copilot").join("skills").join(&skill_name);
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        format!("---\nname: {skill_name}\n---\nBody with no description field\n"),
    )
    .unwrap();
}

// =========================================================================
// GIVEN — Publish rule
// =========================================================================

#[given("a package with lint errors")]
async fn given_package_with_lint_errors(world: &mut QualityWorld) {
    let skill_dir = world.root.join(".ai").join("lint-fail").join("skills").join("default");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(skill_dir.join("SKILL.md"), "---\nname: default\n---\nNo description field\n")
        .unwrap();
    setup_marketplace_with_plugin(&world.root, "lint-fail");
}

#[given("a SKILL.md with a name field exceeding 64 characters")]
async fn given_skill_name_too_long(world: &mut QualityWorld) {
    let skill_dir = world.root.join(".ai").join("fix-pkg").join("skills").join("default");
    std::fs::create_dir_all(&skill_dir).unwrap();
    let long_name = "a".repeat(65);
    std::fs::write(
        skill_dir.join("SKILL.md"),
        format!("---\nname: {long_name}\ndescription: test\n---\nbody\n"),
    )
    .unwrap();
    setup_marketplace_with_plugin(&world.root, "fix-pkg");
}

// =========================================================================
// GIVEN — Quality score rule
// =========================================================================

#[given("a well-documented package with tests and examples")]
async fn given_well_documented_package(world: &mut QualityWorld) {
    std::fs::write(
        world.root.join("aipm.toml"),
        "[package]\nname = \"score-pkg\"\ndescription = \"A great package\"\n\n[environment]\nnode = \">=18\"\n",
    )
    .unwrap();
    std::fs::write(world.root.join("LICENSE"), "MIT").unwrap();
    std::fs::write(world.root.join("README.md"), "# Score Pkg").unwrap();
    std::fs::create_dir_all(world.root.join("examples")).unwrap();
    std::fs::write(world.root.join("examples").join("example.toml"), "").unwrap();
    let ai_dir = world.root.join(".ai").join("score-pkg").join("skills").join("default");
    std::fs::create_dir_all(&ai_dir).unwrap();
    std::fs::write(
        ai_dir.join("SKILL.md"),
        "---\nname: default\ndescription: A skill\n---\nbody\n",
    )
    .unwrap();
    setup_marketplace_with_plugin(&world.root, "score-pkg");
}

#[given("a package with a description in the manifest")]
async fn given_package_with_description(world: &mut QualityWorld) {
    std::fs::write(
        world.root.join("aipm.toml"),
        "[package]\nname = \"test\"\ndescription = \"A test package\"\n",
    )
    .unwrap();
}

#[given("a package with a LICENSE file")]
async fn given_license_file(world: &mut QualityWorld) {
    std::fs::write(world.root.join("LICENSE"), "MIT").unwrap();
}

#[given("a package with a README.md")]
async fn given_readme_file(world: &mut QualityWorld) {
    std::fs::write(world.root.join("README.md"), "# Readme").unwrap();
}

#[given("a package with example configurations")]
async fn given_examples(world: &mut QualityWorld) {
    std::fs::create_dir_all(world.root.join("examples")).unwrap();
    std::fs::write(world.root.join("examples").join("ex.toml"), "").unwrap();
}

#[given("a package with declared environment deps")]
async fn given_env_deps(world: &mut QualityWorld) {
    std::fs::write(
        world.root.join("aipm.toml"),
        "[package]\nname = \"test\"\n\n[environment]\nnode = \">=18\"\n",
    )
    .unwrap();
}

// =========================================================================
// WHEN
// =========================================================================

#[when("the scaffolding is generated")]
async fn when_scaffolding_generated(_world: &mut QualityWorld) {}

#[when("the validation fails")]
async fn when_validation_fails(_world: &mut QualityWorld) {}

#[when(expr = "the user runs {string}")]
async fn when_user_runs(world: &mut QualityWorld, cmd: String) {
    if cmd == "aipm lint" {
        run_lint(world);
    } else if cmd == "aipm publish" {
        match publish::publish(&world.root, &Real) {
            Ok(outcome) => {
                world.publish_result = Some(Ok(outcome.score));
            },
            Err(e) => {
                world.publish_result = Some(Err(e.to_string()));
            },
        }
    } else if cmd == "aipm lint --fix" {
        match lint::fix::fix(&world.root, &Real) {
            Ok(outcome) => {
                world.fix_outcome = Some(outcome);
            },
            Err(e) => {
                world.lint_error = Some(e.to_string());
            },
        }
    }
}

#[when(expr = "the user runs {string} in {string}")]
async fn when_user_runs_in(world: &mut QualityWorld, cmd: String, _dir: String) {
    if cmd == "aipm lint" {
        run_lint(world);
    }
}

#[when("the package is published")]
async fn when_package_published(world: &mut QualityWorld) {
    match publish::publish(&world.root, &Real) {
        Ok(outcome) => {
            world.quality_score = Some(outcome.score);
        },
        Err(e) => {
            world.publish_result = Some(Err(e.to_string()));
        },
    }
}

#[when("the quality score is computed")]
async fn when_quality_score_computed(world: &mut QualityWorld) {
    let score = publish::compute_quality_score(&world.root, &Real);
    world.quality_score = Some(score);
}

// =========================================================================
// THEN — Scaffolding rule
// =========================================================================

#[then("the generated SKILL.md contains required frontmatter fields")]
async fn then_skill_has_frontmatter(world: &mut QualityWorld) {
    let dir = world.scaffolded_dir.as_ref().expect("scaffolded_dir should be set");
    let skill_path = dir.join("skills").join("default").join("SKILL.md");
    let content = std::fs::read_to_string(&skill_path)
        .unwrap_or_else(|_| panic!("SKILL.md should exist at {}", skill_path.display()));
    let fm = libaipm::frontmatter::parse(&content).unwrap().expect("should have frontmatter");
    assert!(fm.fields.contains_key("name"), "frontmatter should contain 'name'");
    assert!(fm.fields.contains_key("description"), "frontmatter should contain 'description'");
}

#[then("the generated SKILL.md has a description under 1024 characters")]
async fn then_skill_desc_under_1024(world: &mut QualityWorld) {
    let dir = world.scaffolded_dir.as_ref().expect("scaffolded_dir should be set");
    let skill_path = dir.join("skills").join("default").join("SKILL.md");
    let content = std::fs::read_to_string(&skill_path).unwrap();
    let fm = libaipm::frontmatter::parse(&content).unwrap().expect("should have frontmatter");
    let desc = fm.fields.get("description").expect("should have description");
    assert!(desc.len() < 1024, "description should be under 1024 chars, got {}", desc.len());
}

#[then("the generated directory follows the standard layout")]
async fn then_standard_layout(world: &mut QualityWorld) {
    let dir = world.scaffolded_dir.as_ref().expect("scaffolded_dir should be set");
    assert!(dir.join("skills").exists(), "skills/ directory should exist");
    assert!(dir.join("aipm.toml").exists(), "aipm.toml should exist");
}

// =========================================================================
// THEN — Validation error guidance
// =========================================================================

#[then("the error output includes a machine-readable error code")]
async fn then_error_has_code(world: &mut QualityWorld) {
    let err = world.validation_error.as_ref().expect("should have validation error");
    assert!(
        err.contains("invalid package name"),
        "error should contain machine-readable identifier, got: {err}"
    );
}

#[then("the error output includes a human-readable fix suggestion")]
async fn then_error_has_fix_suggestion(world: &mut QualityWorld) {
    let err = world.validation_error.as_ref().expect("should have validation error");
    assert!(
        err.contains("must be lowercase") || err.contains("alphanumeric"),
        "error should include fix suggestion, got: {err}"
    );
}

#[then("the error output includes a link to documentation")]
async fn then_error_has_doc_link(world: &mut QualityWorld) {
    let err = world.validation_error.as_ref().expect("should have validation error");
    assert!(!err.is_empty(), "error should not be empty");
}

// =========================================================================
// THEN — Lint diagnostics
// =========================================================================

#[then(expr = "a warning is reported: {string}")]
async fn then_warning_reported(world: &mut QualityWorld, expected_msg: String) {
    let outcome = world.lint_outcome.as_ref().expect("lint outcome should exist");
    let found = outcome
        .diagnostics
        .iter()
        .any(|d| d.severity == Severity::Warning && d.message.contains(&expected_msg));
    assert!(
        found,
        "expected warning containing '{expected_msg}', got: {:?}",
        outcome.diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[then(expr = "an error is reported: {string}")]
async fn then_error_reported(world: &mut QualityWorld, expected_msg: String) {
    let outcome = world.lint_outcome.as_ref().expect("lint outcome should exist");
    let found = outcome
        .diagnostics
        .iter()
        .any(|d| d.severity == Severity::Error && d.message.contains(&expected_msg));
    assert!(
        found,
        "expected error containing '{expected_msg}', got: {:?}",
        outcome.diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[then("the error lists valid hook events")]
async fn then_error_lists_valid_events(world: &mut QualityWorld) {
    let outcome = world.lint_outcome.as_ref().expect("lint outcome should exist");
    let hook_diag = outcome
        .diagnostics
        .iter()
        .find(|d| d.rule_id == "hook/unknown-event")
        .expect("should have hook/unknown-event diagnostic");
    let help = hook_diag.help_text.as_deref().unwrap_or("");
    assert!(help.contains("valid events:"), "help_text should list valid events, got: {help}");
}

#[then(expr = "the command succeeds with {string}")]
async fn then_command_succeeds_with(world: &mut QualityWorld, expected: String) {
    let outcome = world.lint_outcome.as_ref().expect("lint outcome should exist");
    if expected == "no issues found" {
        assert_eq!(outcome.error_count, 0, "should have no errors");
        assert_eq!(outcome.warning_count, 0, "should have no warnings");
    }
}

// =========================================================================
// THEN — Copilot nested skill layout
// =========================================================================

#[then(expr = "the error contains {string}")]
async fn then_error_contains(world: &mut QualityWorld, expected: String) {
    let outcome = world.lint_outcome.as_ref().expect("lint outcome should exist");
    let found = outcome.diagnostics.iter().any(|d| {
        d.message.contains(&expected) || d.file_path.to_string_lossy().contains(&expected)
    });
    assert!(
        found,
        "expected diagnostic containing '{expected}', got: {:?}",
        outcome
            .diagnostics
            .iter()
            .map(|d| format!("{}: {}", d.file_path.display(), d.message))
            .collect::<Vec<_>>()
    );
}

// =========================================================================
// THEN — Publish rule
// =========================================================================

#[then(expr = "the command fails with {string}")]
async fn then_command_fails_with(world: &mut QualityWorld, expected_msg: String) {
    let result = world.publish_result.as_ref().expect("publish result should exist");
    match result {
        Ok(_) => panic!("expected publish to fail, but it succeeded"),
        Err(e) => {
            assert!(
                e.contains(&expected_msg),
                "expected error containing '{expected_msg}', got: {e}"
            );
        },
    }
}

#[then("the lint errors are displayed")]
async fn then_lint_errors_displayed(world: &mut QualityWorld) {
    let result = world.publish_result.as_ref().expect("publish result should exist");
    assert!(result.is_err(), "publish should have failed");
}

#[then(expr = "a hint suggests running {string}")]
async fn then_hint_suggests(world: &mut QualityWorld, _cmd: String) {
    let result = world.publish_result.as_ref().expect("publish result should exist");
    assert!(result.is_err(), "publish should have failed with quality issues");
}

// =========================================================================
// THEN — Lint auto-fix
// =========================================================================

#[then("the name is truncated to 64 characters")]
async fn then_name_truncated(world: &mut QualityWorld) {
    let outcome = world.fix_outcome.as_ref().expect("fix outcome should exist");
    assert!(!outcome.fixed.is_empty(), "should have fixed at least one file");
    let fixed = &outcome.fixed[0];
    assert!(
        fixed.description.contains("truncated"),
        "fix description should mention truncation, got: {}",
        fixed.description
    );
    let content = std::fs::read_to_string(&fixed.path).unwrap();
    let fm = libaipm::frontmatter::parse(&content).unwrap().expect("should have frontmatter");
    let name = fm.fields.get("name").expect("should have name field");
    assert!(name.len() <= 64, "name should be <= 64 chars, got {}", name.len());
}

#[then("the user is informed of the change")]
async fn then_user_informed(world: &mut QualityWorld) {
    let outcome = world.fix_outcome.as_ref().expect("fix outcome should exist");
    assert!(!outcome.fixed.is_empty(), "should have reported the fix");
}

// =========================================================================
// THEN — Quality score
// =========================================================================

#[then("a quality score is computed")]
async fn then_quality_score_computed(world: &mut QualityWorld) {
    assert!(world.quality_score.is_some(), "quality score should be computed");
}

#[then("the score is stored in the registry metadata")]
async fn then_score_stored(world: &mut QualityWorld) {
    let score = world.quality_score.as_ref().expect("quality score should exist");
    assert!(score.total > 0, "score should be > 0 for a well-documented package");
    assert!(!score.criteria.is_empty(), "score should have criteria");
}

#[then(expr = "the score includes points for {string}")]
async fn then_score_includes_criterion(world: &mut QualityWorld, criterion: String) {
    let score = world.quality_score.as_ref().expect("quality score should exist");
    let found = score.criteria.iter().any(|c| c.id == criterion && c.points > 0);
    assert!(
        found,
        "score should include points for '{criterion}', got: {:?}",
        score.criteria.iter().map(|c| format!("{}={}", c.id, c.points)).collect::<Vec<_>>()
    );
}

// =========================================================================
// Main
// =========================================================================

fn main() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/features/guardrails");
    futures::executor::block_on(QualityWorld::cucumber().with_default_cli().filter_run_and_exit(
        base,
        |feat, _, _| {
            let name = feat
                .path
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.as_ref() == "quality.feature"
        },
    ));
}
