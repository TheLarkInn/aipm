# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

## [0.26.1] - 2026-12-13

## [0.26.0] - 2026-12-07

### Bug Fixes
- Resolve clippy::manual_is_variant_and from Rust 1.98 stable (3704870)
- Move suite to aipm crate and exit non-zero on failure ([#6717](https://github.com/TheLarkInn/aipm/pull/6717)) ([#6927](https://github.com/TheLarkInn/aipm/pull/6927)) (25943b5)
- Use engine-agnostic tool names in starter agent template ([#6943](https://github.com/TheLarkInn/aipm/pull/6943)) (b29b709)
- Generate copilot settings.json with correct 'local' source type ([#852](https://github.com/TheLarkInn/aipm/pull/852)) ([#6947](https://github.com/TheLarkInn/aipm/pull/6947)) (985df3f)
- Remove matches! guard branch in hard_link test for coverage ([#6967](https://github.com/TheLarkInn/aipm/pull/6967)) (e7d7793)
- Remove process-wide cwd change that races with git clone tests ([#6975](https://github.com/TheLarkInn/aipm/pull/6975)) (cf2f629)

### CI/CD
- Clear all compile warnings ([#6925](https://github.com/TheLarkInn/aipm/pull/6925)) (a58b79e)

### Documentation
- Add cargo install fallback and fix installer section ([#204](https://github.com/TheLarkInn/aipm/pull/204)) ([#6936](https://github.com/TheLarkInn/aipm/pull/6936)) (a34f4c6)
- Bump AIPM_VERSION example from 0.24.2 to 0.25.1 in README ([#6951](https://github.com/TheLarkInn/aipm/pull/6951)) (50bcbfe)
- Document pack init plugin.json auto-detection ([#6924](https://github.com/TheLarkInn/aipm/pull/6924)) ([#6980](https://github.com/TheLarkInn/aipm/pull/6980)) (8958d1a)
- Document `aipm pack init --marketplace` flag ([#6983](https://github.com/TheLarkInn/aipm/pull/6983)) (e9e04c9)
- Document ai reporter and auto-detection ([#6985](https://github.com/TheLarkInn/aipm/pull/6985)) (b014a3e)
- Document cargo binstall install option ([#6986](https://github.com/TheLarkInn/aipm/pull/6986)) (cb588a8)
- Document aipm publish command ([#7134](https://github.com/TheLarkInn/aipm/pull/7134)) (02a96c2)

### Features
- Auto-detect .claude-plugin/plugin.json and pre-fill wizard fields ([#6923](https://github.com/TheLarkInn/aipm/pull/6923)) (40fa09e)
- Add --marketplace flag to aipm pack init ([#6931](https://github.com/TheLarkInn/aipm/pull/6931)) (5b0455a)
- Add plugin/runtime-requirements rule ([#6934](https://github.com/TheLarkInn/aipm/pull/6934)) (b084303)
- Add AI reporter with auto-detection for LLM runtimes ([#6938](https://github.com/TheLarkInn/aipm/pull/6938)) (76ec001)
- Auto-run aipm init when .ai/ is missing ([#853](https://github.com/TheLarkInn/aipm/pull/853)) ([#6949](https://github.com/TheLarkInn/aipm/pull/6949)) (522fd5d)
- Implement dependency resolution BDD scenarios ([#1](https://github.com/TheLarkInn/aipm/pull/1)) ([#7005](https://github.com/TheLarkInn/aipm/pull/7005)) (2645532)
- Wire lockfile BDD scenarios (12 scenarios, all passing) ([#7007](https://github.com/TheLarkInn/aipm/pull/7007)) (b946748)
- Enable dependencies/features.feature BDD scenarios ([#7009](https://github.com/TheLarkInn/aipm/pull/7009)) (16f1430)
- Enable registry security BDD scenarios ([#7](https://github.com/TheLarkInn/aipm/pull/7)) ([#7084](https://github.com/TheLarkInn/aipm/pull/7084)) (23bd31a)
- Write marketplace.json and plugin.json under .plugin/ for Copilot sources ([#7086](https://github.com/TheLarkInn/aipm/pull/7086)) (41888b0)
- Implement yank, un-yank and deprecation operations ([#7090](https://github.com/TheLarkInn/aipm/pull/7090)) (560cea5)
- Implement registry link BDD scenarios ([#9](https://github.com/TheLarkInn/aipm/pull/9)) ([#7093](https://github.com/TheLarkInn/aipm/pull/7093)) (345abb2)
- Implement BDD tests for local-and-registry coexistence ([#10](https://github.com/TheLarkInn/aipm/pull/10)) ([#7095](https://github.com/TheLarkInn/aipm/pull/7095)) (f7da453)
- Implement environment dependency checking (issue #12) ([#7098](https://github.com/TheLarkInn/aipm/pull/7098)) (79d359e)
- Implement compositional reuse feature ([#14](https://github.com/TheLarkInn/aipm/pull/14)) ([#7100](https://github.com/TheLarkInn/aipm/pull/7100)) (e1c467a)
- Implement cross-stack portability BDD scenarios ([#15](https://github.com/TheLarkInn/aipm/pull/15)) ([#7101](https://github.com/TheLarkInn/aipm/pull/7101)) (f0d1dd9)
- Implement environment host versioning ([#54](https://github.com/TheLarkInn/aipm/pull/54)) ([#7105](https://github.com/TheLarkInn/aipm/pull/7105)) (6f1cec0)
- Enable registry install feature (23 BDD scenarios) ([#7122](https://github.com/TheLarkInn/aipm/pull/7122)) (fba4535)
- Enable dependencies/patching.feature BDD scenarios ([#7119](https://github.com/TheLarkInn/aipm/pull/7119)) ([#7125](https://github.com/TheLarkInn/aipm/pull/7125)) (ebfd4c8)
- Enable registry publish feature (17 BDD scenarios) ([#7127](https://github.com/TheLarkInn/aipm/pull/7127)) ([#7129](https://github.com/TheLarkInn/aipm/pull/7129)) (42c9f61)

### Performance
- Extract lsp module into libaipm feature and drop dev debuginfo ([#7135](https://github.com/TheLarkInn/aipm/pull/7135)) (ee9749b)
- Extract lsp module into libaipm feature and drop dev debuginfo ([#7137](https://github.com/TheLarkInn/aipm/pull/7137)) (83b559d)

### Refactoring
- Eliminate unreachable branches in copilot agent detector ([#6966](https://github.com/TheLarkInn/aipm/pull/6966)) (d95467c)

### Testing
- Cover mkdir failure branch in LockedFile::open (b3ed660)
- Cover Copilot marketplace detection in make::discovery ([#6902](https://github.com/TheLarkInn/aipm/pull/6902)) (edf2080)
- Cover try_init failure branch in logging::init ([#6953](https://github.com/TheLarkInn/aipm/pull/6953)) (8ba5264)
- Cover Option::deserialize error branch in engine_set_serde ([#6956](https://github.com/TheLarkInn/aipm/pull/6956)) (bb93bf6)
- Cover engine_set_serde deserialize error branch ([#6961](https://github.com/TheLarkInn/aipm/pull/6961)) (77608e2)
- Cover stub adapter to_artifact error path ([#6965](https://github.com/TheLarkInn/aipm/pull/6965)) (70aec15)
- Cover corrupt index parse error and eliminate uncovered test branches ([#6968](https://github.com/TheLarkInn/aipm/pull/6968)) (e1bd761)
- Cover create_dir_all and write_file error paths in make::plugin ([#6969](https://github.com/TheLarkInn/aipm/pull/6969)) (7a053cf)
- Cover read error propagation in link_state add/remove/list ([#6970](https://github.com/TheLarkInn/aipm/pull/6970)) (3dbefb7)
- Replace verbose git closures with run_git helper ([#6974](https://github.com/TheLarkInn/aipm/pull/6974)) (79e4756)
- Cover ep_changed-only branch in Copilot adaptor ([#6978](https://github.com/TheLarkInn/aipm/pull/6978)) (a4f7006)
- Cover branches in wizard/inquire_backend.rs ([#6990](https://github.com/TheLarkInn/aipm/pull/6990)) (47c14b1)
- Cover None-validator branches in MockBackend ([#6991](https://github.com/TheLarkInn/aipm/pull/6991)) (928c4db)
- Cover uncovered branches in engine_set_serde via JSON deserializer ([#6995](https://github.com/TheLarkInn/aipm/pull/6995)) (f5d0e8a)
- Cover None branch of write_file_with_parents ([#6997](https://github.com/TheLarkInn/aipm/pull/6997)) (98dd458)
- Cover false branch in hard_link.rs assemble_missing_hash_returns_error ([#7000](https://github.com/TheLarkInn/aipm/pull/7000)) (de1397c)
- Cover create_dir_all error branch in write_file_with_parents ([#7001](https://github.com/TheLarkInn/aipm/pull/7001)) (4d81554)
- Cover all-unknown engines error branch in types.rs ([#7003](https://github.com/TheLarkInn/aipm/pull/7003)) (e24fc21)
- Cover create_dir_all error branch in write_file_with_parents ([#7004](https://github.com/TheLarkInn/aipm/pull/7004)) (0de9c2d)
- Cover is_symlink Err branch for nonexistent path ([#7008](https://github.com/TheLarkInn/aipm/pull/7008)) (8c8c2e9)
- Cover false branch of is_exact for compound ranges in version.rs ([#7015](https://github.com/TheLarkInn/aipm/pull/7015)) (41ac2dc)
- Cover non-empty parent branch in write_file_with_parents ([#7011](https://github.com/TheLarkInn/aipm/pull/7011)) ([#7017](https://github.com/TheLarkInn/aipm/pull/7017)) (b022b85)
- Cover merge_features optional-dep branches ([#7085](https://github.com/TheLarkInn/aipm/pull/7085)) (93d7728)
- Cover BFS revisit branch in detect_cycle ([#7099](https://github.com/TheLarkInn/aipm/pull/7099)) (90daaa9)
- Cover remaining branches in portability.rs ([#7116](https://github.com/TheLarkInn/aipm/pull/7116)) (9534013)
- Cover uncovered branches in manifest_editor.rs ([#7126](https://github.com/TheLarkInn/aipm/pull/7126)) (dccd6c3)

### Lodestone
- Fix-clippy-rust-1-100 ([#6679](https://github.com/TheLarkInn/aipm/pull/6679)) (45a3b79)

## [0.25.1] - 2026-08-14

### Documentation
- Update CHANGELOG and README for v0.25.0 ([#884](https://github.com/TheLarkInn/aipm/pull/884)) (80bd042)

### Testing
- Cover package-only manifest in compare_and_warn (e865eab)
- Cover scaffold_marketplace ai_existed=true with no_starter=false branch (4809d41)
- Cover compare_and_warn matching-engines guard branch (3a3d6d3)

## [0.25.0] - 2026-05-11

### Documentation
- Add `.github/copilot-instructions.md` to README `aipm lint` and `aipm lsp` file pattern lists ([#835](https://github.com/TheLarkInn/aipm/pull/835)) (c98c68d)
- Fix Copilot skill layouts in README and rule count in configuring-lint ([#836](https://github.com/TheLarkInn/aipm/pull/836)) (a495874)
- Fix `libaipm-engine-spec` helper function signatures in README ([#846](https://github.com/TheLarkInn/aipm/pull/846)) (39a75aa)

### Features
- Make aipm init idempotent over existing artifacts ([#850](https://github.com/TheLarkInn/aipm/pull/850)) ([#861](https://github.com/TheLarkInn/aipm/pull/861)) (4987783)

### Testing
- Cover clone_index success path (line 87) (da6294d)
- Cover non-object JSON branch in claude adaptor (3acf253)
- Cover EmptyIdentifier branch in Spec::from_str (06868c7)
- Cover emit error-propagation paths in unified migrate (cae0110)
- Cover empty-artifacts non-package-scoped branch (7df87a4)
- Cover unsafe name checks in emit_plugin_with_name (1be2f26)
- Cover adaptor.apply() == false branch in init() (6e900fc)
- Cover anonymous-remote branch and fix serve_one branch (1693526)
- Cover ValidatedPath::new error paths via public API (1103216)

### Features
- `aipm init` is now idempotent over pre-existing `aipm.toml` and `.ai/` artifacts. Both are reused with `tracing::info!` events instead of returning a hard error. Engine-aware fan-out: `scaffold_marketplace` writes the engine-appropriate `marketplace.json` (e.g. `.claude-plugin/marketplace.json` for Claude, `.github/plugin/marketplace.json` for Copilot) for every engine in `opts.engines_scaffold` ([#850](https://github.com/TheLarkInn/aipm/issues/850)).

### Breaking Changes
- Removed `workspace_init::Error::WorkspaceAlreadyInitialized` and `workspace_init::Error::MarketplaceAlreadyExists`. Added `workspace_init::Error::ExistingManifestInvalid { path, source }` and `workspace_init::Error::ExistingMarketplaceInvalid { path, source }` for the only remaining hard-fail paths (malformed pre-existing files). `workspace_init::InitAction` gains four variants: `WorkspaceFoundExisting`, `MarketplaceFoundExisting`, `MarketplaceManifestWritten { engine, path }`, `MarketplaceManifestFoundExisting { engine, path }` ([#850](https://github.com/TheLarkInn/aipm/issues/850)).
- `make/discovery.rs::find_marketplace` now iterates `Engine::ALL` and accepts a marketplace under any engine's path. Previously only `.claude-plugin/marketplace.json` was recognised ([#850](https://github.com/TheLarkInn/aipm/issues/850)).

## [0.24.2] - 2026-05-07

### Documentation
- Add `libaipm-engine-spec` crate reference to README ([#809](https://github.com/TheLarkInn/aipm/pull/809)) (180fd96)
- Fix `VALID_TOOLS` type and description in `libaipm-engine-spec` reference table ([#815](https://github.com/TheLarkInn/aipm/pull/815)) (e3508d7)

### Testing
- Cover format_engine_list/format_toml_string_array multi-engine branches (3411689)
- Cover make_temp_dir cleanup-existing-dir branch (3bd18e7)
- Cover all branches in migrate/mod.rs (4daf305)
- Cover format_marker_string single-marker branch and empty engines list (d6f51d3)
- Cover I/O error paths in lock(), store_file(), and store_package() (e270bf6)
- Cover non-Agent dedup skip and missing-source early return (bd3db82)
- Cover source_root.file_name() == None branch in lint loop (1cc0628)
- Cover fallback sort_by comparator with 2+ artifacts (ec2be88)
- Cover read_dir and read_to_string error paths in OutputStyleDetector (a8ae014)

## [0.24.1] - 2026-05-06

### Bug Fixes
- Address #793 — ADO log-command injection, lint path containment, NuGet hardening ([#804](https://github.com/TheLarkInn/aipm/pull/804)) (fe598f0)

### Testing
- Cover wrong-filename guard branches in match_marketplace and match_plugin_json (7608d30)

## [0.24.0] - 2026-05-05

### Features
- Engine API schema source-of-truth (libaipm-engine-spec crate) ([#771](https://github.com/TheLarkInn/aipm/pull/771)) (14a7f4f)

## [0.23.1] - 2026-05-04

### Testing
- Cover enumerate_sources early-return for nonexistent source dir (366c10d)
- Cover dedup_agent_artifacts and is_dot_agent_md branches (7fd5e29)
- Cover counts() empty-set branch and fix guard branch (72cab6f)

## [0.23.0] - 2026-05-01

### Documentation
- Add NuGet installation guide and update CHANGELOG for v0.22.4 ([#702](https://github.com/TheLarkInn/aipm/pull/702)) (fbb0eca)

### Testing
- Cover fetch_index error path when cache .git is invalid (0e641f1)
- Cover cmd_lint text/color branches and fix lockfile assertion short-circuits (8a9d094)
- Cover default Fs trait method implementations (91f68de)

## [0.22.5] - 2026-04-30

### Documentation
- Add Azure DevOps NuGet installation guide ([#664](https://github.com/TheLarkInn/aipm/pull/664)) (80fe35c)
- Bump example AIPM_VERSION to 0.22.4 ([#704](https://github.com/TheLarkInn/aipm/pull/704)) (12d758c)

## [0.22.4] - 2026-04-24

### Features
- Automatic nuget.org publishing pipeline ([#651](https://github.com/TheLarkInn/aipm/pull/651)) (134d94a)

### Miscellaneous
- Release v0.22.3 ([#607](https://github.com/TheLarkInn/aipm/pull/607)) (78d3d4b)

### Testing
- Cover CiAzure warning_count==0 branch in reporter (a22aa73)
- Cover download() with success, version-not-found, and checksum-mismatch tests (349c419)
- Cover adaptor.apply() false branch (c7e6632)
- Cover apply_rule_diagnostics branches in lint/mod.rs (d6624b0)
- Cover is_external and matches! guard branches (67911a8)
- Cover Rule trait methods and migrate edge-case paths (1e8b226)
- Cover ColorChoice::Always path through Human::report() (802e642)
- Cover uncovered feature-activation branches (1c12ffc)
- Cover write_cleanup_plan skip-shared-config in recursive report (94851ea)
- Cover cache_policy and cache_ttl_secs update branches (0c1d984)
- Cover detectors.is_empty() fallback branch in migrate_single_source (7291b8a)
- Add coverage for emitter write-failure and edge-case branches (0b28c4c)
- Cover DiscoveredSource::claude_dir() backward-compat alias (a131d20)
- Cover cmd_lint error path and string severity config override (fa0ae63)
- Cover unrecognized-file skip branch in discover_features (0933f87)
- Cover format_errors branches in Error::Multiple display (0a66bb5)

## [0.22.3] - 2026-04-20

### Documentation
- Add `--engine both` example to README `aipm make plugin` section ([#546](https://github.com/TheLarkInn/aipm/pull/546)) (c4c394e)
- Fix incorrect marketplace directory path in README `aipm init` section ([#567](https://github.com/TheLarkInn/aipm/pull/567)) (22c161f)

### Features
- Enrich Azure DevOps reporter for developer/agent troubleshooting ([#604](https://github.com/TheLarkInn/aipm/pull/604)) (29ed709)

### Testing
- Cover adaptor.apply() returning false when already configured (bd8fee8)
- Cover emit_and_register other_files branch (6054c75)
- Cover dest.parent() = None branch in emit_other_files (55e3c79)
- Cover Err branch in check_name_conflicts for unparseable spec (d1ad0dd)
- Remove uncovered short-circuit branches in assertions (00e8e49)
- Cover is_empty True branch via uninitialised submodule (bcdfd3f)
- Cover unsafe artifact name True branch in emit_plugin (68361a7)
- Cover acquire_with_redirect branches (a277e0e)
- Replace if-let with assert_eq to cover missing else branch (aff8880)
- Cover unknown source type fallback to all detectors (16339c7)
- Cover marketplace must_parse error branch and diamond dependency resolution (ea0f7c6)
- Cover dest.parent() = None branch in copy_referenced_scripts (9a30b98)
- Cover registered_entries empty branch when other_files non-empty (a69250c)
- Cover None branch of to_str() in gc() for non-UTF-8 filenames (9cfa49e)
- Remove unreachable if-let branches in migrate tests (634aa2b)
- Fix migrate_other_files_skipped_when_no_artifacts test (bda5d34)
- Cover IO error branch in McpDetector::detect (aad8685)
- Replace dead-branch test patterns to improve coverage (17d89a5)
- Cover assembled-dir removal branch in unlink_package (b6e05a5)
- Cover error and already-registered branches in make/mod.rs (2519386)
- Cover day_of_year_to_month_day overflow fallback and agent detector empty-entry path (68f6de5)
- Replace uncoverable closure with validate() in sha512_binary_data (7e067e3)
- Cover gc() Err branch when entries dir is unreadable (9d8497a)
- Add coverage for global ignore_paths, resolve_dir dot, and lint source validation (4f2ecb4)
- Cover PluginAlreadyRegistered branch in register_in_marketplace (12a75af)
- Cover create_dir_all error path in Git::new() (95bce4c)
- Cover AsRef<str> for ValidatedPath and Platform::deserialize (6ab1529)
- Cover scaffold_marketplace write-error branches (909eb33)
- Cover None frontmatter arm in skill_missing_desc (3039966)
- Cover read_to_string error propagation in detect() (f58925d)
- Cover None branch of file_name() in emit_other_files (eb5d49e)

## [0.22.2] - 2026-04-15

### Testing
- Cover empty-slice branch in insert_string_array (3435d55)
- Cover recursive migration and OtherFileMigrated branches (ae08c43)
- Cover non-UTF-8 branch in MockFs::write_file (a448676)
- Cover migrate_recursive non-dry-run path (e4df747)
- Cover engine=\"both\" branch in make_plugin (e8715d7)

## [0.22.1] - 2026-04-14

### Documentation
- Add `aipm make plugin` command documentation ([#513](https://github.com/TheLarkInn/aipm/pull/513)) (7813296)
- Add `aipm update` guide and lockfile semantics reference ([#508](https://github.com/TheLarkInn/aipm/pull/508)) (2b94a6c)
- Add `make` to README command table and missing `See also` links ([#516](https://github.com/TheLarkInn/aipm/pull/516)) (8506b00)
- Fix init paths, registry caveat, aipm-pack note, and roadmap status markers ([#517](https://github.com/TheLarkInn/aipm/pull/517)) (49a36db)

### Features
- Merge aipm-pack into aipm ([#417](https://github.com/TheLarkInn/aipm/pull/417)) ([#522](https://github.com/TheLarkInn/aipm/pull/522)) (eab803d)

### Testing
- Cover update_engine_settings when marketplace_dir has no parent (2351c9f)
- Cover non-NotFound I/O error propagation in read_or_create (9ac58ca)

## [0.22.0] - 2026-04-14

### Documentation
- Add uninstall guide cross-reference to README `aipm uninstall` section ([#500](https://github.com/TheLarkInn/aipm/pull/500)) (0acf52a)
- Add `generate` and `wizard` modules to libaipm reference table ([#503](https://github.com/TheLarkInn/aipm/pull/503)) (2de0d46)
- Add `aipm init` workspace initialization guide ([#505](https://github.com/TheLarkInn/aipm/pull/505)) (3d38565)

### Features
- Implement `aipm make plugin` foundational scaffolding command ([#363](https://github.com/TheLarkInn/aipm/pull/363)) ([#511](https://github.com/TheLarkInn/aipm/pull/511)) (3440a0f)

## [0.21.1] - 2026-04-14

### Bug Fixes
- Preserve real serde errors in settings and marketplace parse paths ([#496](https://github.com/TheLarkInn/aipm/pull/496)) (06bc32f)

### Documentation
- Add `instructions/oversized` example to workspace lints in README ([#492](https://github.com/TheLarkInn/aipm/pull/492)) (46c94fb)
- Update README to reflect 18-rule lint coverage and `instructions/oversized` example ([#487](https://github.com/TheLarkInn/aipm/pull/487)) (3c88808)

## [0.21.0] - 2026-04-14

### Refactoring
- DRY Rust architecture — eliminate duplication across workspace ([#494](https://github.com/TheLarkInn/aipm/pull/494)) (1d27d3d)

## [0.20.6] - 2026-04-13

## [0.20.5] - 2026-04-13

### Testing
- Cover Deserialize error path when input is not a string (46d6087)
- Cover acquire_git clone-failure and git_ref branches (31b0026)
- Cover emit_extension_files dest.parent() None branch (4d753f0)
- Cover run_git_clone success path via local repo clone (8202817)
- Cover acquire_git subdirectory path branches (e399d30)
- Eliminate dead None-arm branch in register_skips_already_registered (96663da)
- Cover Error::Manifest branches for invalid manifest and malformed lockfile (1087889)

## [0.20.4] - 2026-04-12

### Documentation
- Add instruction file patterns to VS Code LSP document selector ([#466](https://github.com/TheLarkInn/aipm/pull/466)) (8497d8d)

### Testing
- Cover None branch of dest.parent() in emit_skill_files (227c4f5)
- Cover False branches of .any() closures in MockFs test helpers (5b76bc6)

## [0.20.3] - 2026-04-12

## [0.20.2] - 2026-04-12

### Features
- Dogfood aipm lint on this repo ([#426](https://github.com/TheLarkInn/aipm/pull/426)) ([#460](https://github.com/TheLarkInn/aipm/pull/460)) (cd56ceb)

## [0.20.1] - 2026-04-12

### Testing
- Cover touch_entry False branch when key absent from index (32ccca9)
- Cover unsafe markdown link and unclosed paren branches (460deb7)
- Cover warn-and-skip path for non-regular skill files (899a4e7)
- Cover resolve_imports char-limit True branch (5aa9a3b)
- Extract make_temp_dir helper to cover cleanup-guard True branch (ff89580)
- Cover locate_json_key None path and check_file malformed JSON (f093fe3)

## [0.20.0] - 2026-04-11

### Documentation
- Add missing install guide links to `aipm install` See also section ([#422](https://github.com/TheLarkInn/aipm/pull/422)) (faa0849)
- Fix Claude Code LSP artifact listing in README and add v0.19.7 changelog ([#425](https://github.com/TheLarkInn/aipm/pull/425)) (b81ea0d)

### Features
- Add instructions/oversized rule for instruction file size limits ([#434](https://github.com/TheLarkInn/aipm/pull/434)) (064d377)

### Testing
- Cover MockFs::exists short-circuit branch in cleanup.rs (0e66530)

## [0.19.7] - 2026-04-11

### Bug Fixes
- Scan .github/copilot/ for skills (default copilot-cli path) ([#415](https://github.com/TheLarkInn/aipm/pull/415)) (44687f9)

### Documentation
- Add VS Code extension guide and aipm lsp command reference ([#411](https://github.com/TheLarkInn/aipm/pull/411)) (8dfd32f)
- Add VS Code extension setup guide and fix project structure ([#412](https://github.com/TheLarkInn/aipm/pull/412)) (9582f5a)
- Add editor schema support section to README ([#419](https://github.com/TheLarkInn/aipm/pull/419)) (d333739)

### Testing
- Cover FailFs::write_file false branch in init (f2b23fe)
- Add test for marketplace spec with no slash in location (f11a292)

## [0.19.6] - 2026-04-11

### Testing
- Cover locate_json_key False branch when key is on non-first line (e17d81f)
- Cover empty-file snippet branch in Human reporter (c64c712)
- Cover other_files branch in generate_recursive_report (ae3a2d4)
- Cover MockFs::exists file-only branch in cleanup (e58a242)
- Cover False branch of emit_and_register with empty artifacts plan (c39e53c)
- Cover validate_github_owner leading/trailing hyphen branch (7d4e825)
- Cover invalid semver requirement error path (c7e4eb1)
- Cover suppressed source/misplaced-features branch (fdeb137)
- Cover git path-traversal error branch and parse() fallback (c1beb9f)
- Cover make_temp_dir cleanup of existing directory (6c073b1)
- Cover load_lint_config early returns, reporter validation, plugins_dir fallback, and Policy aliases (d7ce7f6)
- Cover gc is_dir false branch for non-directory entries (0635d49)

## [0.19.5] - 2026-04-10

### Features
- VS Code integration for aipm lint ([#377](https://github.com/TheLarkInn/aipm/pull/377)) ([#384](https://github.com/TheLarkInn/aipm/pull/384)) (2a5103b)

## [0.19.4] - 2026-04-10

### Bug Fixes
- Eliminate unreachable None branches in glob_match (04ab684)

### Testing
- Cover is_dir True branch in acquire_local (70d6f20)
- Eliminate uncovered if-let branch in hooks test (db46338)
- Cover symlink-skipping branch in copy_dir_recursive (b4690f5)
- Fix MockFs setup to cover registered_entries None branch (e7905ef)
- Cover wizard Text validate=false/no-help branches and engine marketplace_manifest_path (f764d63)
- Cover put() when old entry dir is already removed (7f571a6)
- Cover BrokenPaths::check_file root-path no-parent branch (2cafaaf)
- Cover has_hooks_yaml and non-empty hook_paths branch (5223f6e)
- Cover wildcard arm in write_cleanup_plan match (081283b)
- Cover the `_ =>` fallback branch in `is_valid_event` (09c6f01)
- Cover setup_skill dedup False branch in skill_missing_name (345aac6)
- Cover update() false-branch when assembled dir exists but checksum stale (8dcc49d)
- Cover make_temp_dir existing-dir cleanup branch in claude adaptor (7762175)
- Cover lockfile-pin conflict in backtrack_and_retry (5e08e40)

## [0.19.3] - 2026-04-08

### Bug Fixes
- Prevent EISDIR crash and add structured tracing ([#327](https://github.com/TheLarkInn/aipm/pull/327)) (6267769)

### Testing
- Cover link_overrides skip branch in link_resolved_packages (69bd146)
- Cover symlink-skipping branch in copy_dir_contents (8face06)
- Cover deduplication branch in make_fs_with_plugins helper (083d3ef)
- Cover implicit else branch for unknown frontmatter fields (ba568d8)
- Cover unknown frontmatter key branch in command_detector (b05259c)
- Cover invalid marketplace location formats and adaptor Ok(false) branch (60a3558)
- Cover acquire_local_from not-found error branch (be048ec)
- Cover removed-dep reconciliation branch in resolve_registry_dependencies (d315f0d)
- Cover acquire_local file-not-dir branch (17ce36d)
- Cover empty mp_name/pj_name branches in FieldMismatch rule (56e6ea8)

## [0.19.2] - 2026-04-08

### Testing
- Cover has_same_major_conflict True branch in queue_transitive_dep (b022e8e)
- Cover choice-point save when more candidates remain (3bde777)
- Cover marketplace.json with wrong parent in classify_feature_kind (c717416)
- Cover agent_md-first dedup skip branch in CopilotAgentDetector (74bccdf)
- Cover wrong-parent branches in classify_feature_kind (68106e7)
- Cover visited.contains branch in resolve_workspace_deps (77a2f27)
- Cover cross-device hard-link fallback branch in link_to (194396c)

## [0.19.1] - 2026-04-07

### Documentation
- Add missing rule reference pages and help_url links ([#304](https://github.com/TheLarkInn/aipm/pull/304)) (a71962f)

### Testing
- Cover previously uncovered branches in dry_run, emitter, spec (bc71bd9)

## [0.19.0] - 2026-04-07

### Bug Fixes
- Correct help_text direction for hook/legacy-event-name rule ([#299](https://github.com/TheLarkInn/aipm/pull/299)) (33e35f0)

### Documentation
- Add missing guides, docs index, and fix lint path matching docs ([#268](https://github.com/TheLarkInn/aipm/pull/268)) (e55a9fb)
- Cross-link lint.md with configuring-lint.md and README ([#272](https://github.com/TheLarkInn/aipm/pull/272)) (5ddc7c9)
- Fix marketplace spec format and document mp: alias ([#279](https://github.com/TheLarkInn/aipm/pull/279)) (da9ec77)
- Add verbosity & logging guide and complete global flags reference ([#300](https://github.com/TheLarkInn/aipm/pull/300)) (a949eb3)

### Features
- Add marketplace and plugin.json lint rules (#287, #288, #289, #290) ([#296](https://github.com/TheLarkInn/aipm/pull/296)) (bef9f3d)

### Testing
- Cover empty cache index and reconciler raw_content branches (f988cc4)
- Cover three missed branches (b5ca98d)
- Cover unknown-field branch in output_style_detector and read_dir error in skill_detector (581b787)
- Cover unknown migrate source fallback and adaptor error paths (3d170a6)
- Cover fs.exists collision branch in emit_other_files (dcd2e5a)
- Cover hook/rewrite missed branches for 90.83% branch coverage (f1b48f8)
- Cover quote/tab/dollar terminator branches in extract_script_references (b9aab2f)
- Cover empty-files branch in write_artifact_section (c25a6c3)

## [0.18.3] - 2026-04-07

### Documentation
- Add lint configuration guide and workspace.lints README example ([#263](https://github.com/TheLarkInn/aipm/pull/263)) (28b77d6)
- Add `aipm lint` and `aipm migrate` how-to guides ([#266](https://github.com/TheLarkInn/aipm/pull/266)) (d750692)

## [0.18.2] - 2026-04-07

### Documentation
- Document install/update/uninstall/link/unlink/list/lint commands and new libaipm modules ([#244](https://github.com/TheLarkInn/aipm/pull/244)) (fa03dcf)

### Testing
- Cover None branch when no artifacts but other files present (8c8a2f0)
- Cover glob_match middle-part-not-found else branch (2fed3ec)
- Cover missed branches in installed::Registry::resolve_spec (28867bd)
- Cover uncovered branches in skill_name_invalid check_file (1253abe)
- Cover check_file no-frontmatter branch in skill rules (9f8c017)
- Cover double-quote and single-quote terminators in check_file (e876d99)
- Cover None branch of path.parent() in write_gitignore (875fd3e)
- Cover empty-URL branch in parse_git_spec (5ecdf5e)
- Cover is_env_enforced closure branches via AIPM_ENFORCE_ALLOWLIST (fe8c0e4)
- Cover is_valid_segment empty-string guard branch (36e5d7c)
- Cover duplicate source-path branch in emit_package_plugin (ec5ee04)
- Cover is_local_path non-alphabetic first-char branch (940e462)
- Cover as_git, as_marketplace, and error-path branches in spec.rs (74814cd)
- Cover scan_agents plugin-is-file branch (a3a1ce3)

## [0.18.1] - 2026-04-06

### Testing
- Cover find_map else-None branch with multi-line hook JSON (7301691)
- Cover None branch of path.parent() in open() (f9f9de6)
- Cover per-rule ignore path True branch in apply_rule_diagnostics (7c213d8)

## [0.18.0] - 2026-04-06

### Features
- Plugin acquisition system with multi-source support ([#233](https://github.com/TheLarkInn/aipm/pull/233)) (379a06d)

### Testing
- Cover structural-key skips in check_file for hook/unknown-event (917f28b)
- Cover CopilotMcpDetector root source-dir else branch (fb8c639)
- Cover Human reporter Renderer::styled() branch (0426d35)
- Cover all error branches in register_plugins (72112a4)

## [0.17.7] - 2026-04-06

## [0.17.6] - 2026-04-05

## [0.17.5] - 2026-04-05

## [0.17.4] - 2026-04-05

## [0.17.3] - 2026-04-05

## [0.17.2] - 2026-04-05

### Features
- Unified single-pass feature discovery fixes #208 ([#211](https://github.com/TheLarkInn/aipm/pull/211)) (ec24fe7)

## [0.17.1] - 2026-04-04

## [0.17.0] - 2026-04-03

### Features
- Lint display UX improvements ([#198](https://github.com/TheLarkInn/aipm/pull/198)) ([#203](https://github.com/TheLarkInn/aipm/pull/203)) (42d9a01)

## [0.16.1] - 2026-04-03

### Features
- Implement verbosity levels across aipm ([#189](https://github.com/TheLarkInn/aipm/pull/189)) ([#195](https://github.com/TheLarkInn/aipm/pull/195)) (7a06b09)

## [0.16.0] - 2026-04-02

### Features
- Use recursive discovery for lint misplaced-features rule ([#190](https://github.com/TheLarkInn/aipm/pull/190)) (4b1cab6)

## [0.15.1] - 2026-04-02

## [0.15.0] - 2026-04-01

### Features
- Detect, report, and migrate unclaimed files during aipm migrate ([#177](https://github.com/TheLarkInn/aipm/pull/177)) (40afc2f)

### Breaking changes
- `PluginPlan` now exposes a new public field. Code that constructs `PluginPlan` directly may need to be updated to initialize this field.
- The `Action` enum gained additional variants. Exhaustive `match` statements over `Action` must be updated to handle the new cases.
- `dry_run::generate_report` had its arity changed. Call sites must be updated to pass the new set of arguments in the correct order.
## [0.14.9] - 2026-04-01

## [0.14.8] - 2026-04-01

### Bug Fixes
- Correct GitHub latest release download URL format in README installers ([#171](https://github.com/TheLarkInn/aipm/pull/171)) (99b7ec5)

## [0.14.7] - 2026-04-01

### Features
- Add `aipm lint` command with 12 rules ([#168](https://github.com/TheLarkInn/aipm/pull/168)) (1020f35)

## [0.14.6] - 2026-03-31

## [0.14.5] - 2026-03-31

### Performance
- System libgit2 in CI + replace reqwest with ureq ([#162](https://github.com/TheLarkInn/aipm/pull/162)) (a908dc9)

## [0.14.4] - 2026-03-31

## [0.14.3] - 2026-03-31

## [0.14.2] - 2026-03-30

## [0.14.1] - 2026-03-29

### Bug Fixes
- Read plugins_dir from manifest and skip self-links ([#148](https://github.com/TheLarkInn/aipm/pull/148)) (dfc3e1c)

## [0.14.0] - 2026-03-28

### Features
- Workspace dependencies resolve and link locally ([#144](https://github.com/TheLarkInn/aipm/pull/144)) (13630b8)

## [0.13.0] - 2026-03-28

### Features
- Add Copilot CLI migrate adapter with 6 new detectors ([#140](https://github.com/TheLarkInn/aipm/pull/140)) (e0b6398)

## [0.12.1] - 2026-03-28

### Miscellaneous
- Update Cargo.toml dependencies

## [0.12.0] - 2026-03-28

### Features
- Add --destructive flag and cleanup wizard ([#130](https://github.com/TheLarkInn/aipm/pull/130)) (225dbd0)

## [0.11.6] - 2026-03-28

### Testing
- Cover load() success path and fix &&-branch miss (6f60b0a)
- Use separate assertions in edition_field_rejected (a3c72ba)

## [0.11.5] - 2026-03-27

### Testing
- Cover manifest load IO error and lockfile write no-parent branch (2c4c257)
- Address review comments — use tempdir and matches! for coverage tests (cfa6b00)

## [0.11.4] - 2026-03-27

### Testing
- Cover starts_with false branch when non-scoped packages present (e0645da)

## [0.11.3] - 2026-03-27

### Testing
- Cover lone-quote guard-fail branch in strip_yaml_quotes (83ac701)

## [0.11.2] - 2026-03-26

### Bug Fixes
- Address PR #104 review comments ([#107](https://github.com/TheLarkInn/aipm/pull/107)) (fa0f2f7)
- Address PR #107 review comments ([#108](https://github.com/TheLarkInn/aipm/pull/108)) (ddb34b1)

## [0.11.1] - 2026-03-26

### Documentation
- Rewrite README with full API docs, roadmap, and apm comparison ([#105](https://github.com/TheLarkInn/aipm/pull/105)) (1aa3cac)

### Features
- Implement install, update, link, lockfile, registry, and resolver pipeline ([#104](https://github.com/TheLarkInn/aipm/pull/104)) (a75d54e)

## [0.11.0] - 2026-03-26

### Refactoring
- Remove edition field from aipm.toml manifests ([#102](https://github.com/TheLarkInn/aipm/pull/102)) (a6c2374)

## [0.10.1] - 2026-03-26

### Features
- Add .tool-usage.log to .ai/.gitignore when starter plugin is installed ([#98](https://github.com/TheLarkInn/aipm/pull/98)) (23796b5)

## [0.10.0] - 2026-03-25

### Features
- Add --name flag to customize marketplace name in aipm init ([#71](https://github.com/TheLarkInn/aipm/pull/71)) (e9a4657)

## [0.9.1] - 2026-03-25

### Bug Fixes
- Marketplace.json descriptions match plugin.json during migrate ([#69](https://github.com/TheLarkInn/aipm/pull/69)) (9588c60)

## [0.9.0] - 2026-03-25

### Bug Fixes
- Respect --no-starter flag in Claude Code adaptor settings.json ([#67](https://github.com/TheLarkInn/aipm/pull/67)) (7e4c41b)

## [0.8.2] - 2026-03-24

### Bug Fixes
- Use serde_json/toml serialization in migrate emitter to prevent invalid output ([#65](https://github.com/TheLarkInn/aipm/pull/65)) (d72aed1)

## [0.8.1] - 2026-03-24

### Testing
- Improve branch coverage and cross-platform test assertions ([#63](https://github.com/TheLarkInn/aipm/pull/63)) (988f585)

## [0.8.0] - 2026-03-24

### Breaking changes
- `libaipm::artifacts::ArtifactKind` has gained new enum variants. Code that matches exhaustively on `ArtifactKind` (for example, using `match` without a wildcard arm) may need to be updated to handle the additional variants.
- `libaipm::artifacts::ArtifactMetadata` has gained a new `raw_content` field. Call sites that construct `ArtifactMetadata` directly via struct literals must be updated to initialize this field.
### Features
- Extend aipm migrate to all .claude/ artifact types ([#61](https://github.com/TheLarkInn/aipm/pull/61)) (10f5be4)

## [0.7.0] - 2026-03-24

### Features
- Suppress plugin manifest generation by default ([#59](https://github.com/TheLarkInn/aipm/pull/59)) (10c5aad)

## [0.6.0] - 2026-03-24

### Breaking changes
- `libaipm::fs::Fs` now requires `Send + Sync`. Any implementations, type aliases, or usages of `Fs` must satisfy these additional trait bounds.
- `libaipm::migrate::Options` has gained a new `max_depth` field. Call sites that construct `Options` directly (including via struct literals) must be updated to initialize this field.
- `libaipm::migrate::Error` has gained a new enum variant. Code that matches on `migrate::Error` may need to be updated to handle the additional variant, especially if using non-exhaustive match patterns.
### Features
- Add recursive .claude/ discovery to aipm migrate ([#57](https://github.com/TheLarkInn/aipm/pull/57)) (5313d5e)

## [0.5.0] - 2026-03-23

### Features
- Add aipm migrate command ([#55](https://github.com/TheLarkInn/aipm/pull/55)) (237f240)

## [0.4.3] - 2026-03-23

## [0.4.2] - 2026-03-23

## [0.4.1] - 2026-03-22

### Documentation
- Add CI and Codecov badges to README ([#48](https://github.com/TheLarkInn/aipm/pull/48)) (df75b44)

## [0.4.0] - 2026-03-22

### Breaking changes
- `libaipm::init::init` now accepts additional parameters to configure initialization. Call sites must be updated to pass the new arguments (or use the new configuration type) when upgrading to this release.
- `libaipm::workspace_init::init` has also gained additional parameters for workspace initialization. Existing callers need to be adjusted to supply the new arguments.
- `ToolAdaptor::apply` has a changed method signature (for example, to receive additional context/inputs). Any implementors and callers of this method must update their implementations and call sites to match the new signature.
### CI/CD
- Enforce 90% branch coverage as correctness gate ([#46](https://github.com/TheLarkInn/aipm/pull/46)) (40c9a04)

## [0.3.5] - 2026-03-21

## [0.3.4] - 2026-03-21

### Bug Fixes
- scaffold-plugin.ts registers new plugins in marketplace.json and settings.json ([#42](https://github.com/TheLarkInn/aipm/pull/42)) (5693c6f)

## [0.3.3] - 2026-03-20

### Bug Fixes
- Correct settings.json schema for enabledPlugins and path ([#40](https://github.com/TheLarkInn/aipm/pull/40)) (0026380)

## [0.3.2] - 2026-03-20

### Testing
- Add marketplace.json output tests across all layers ([#38](https://github.com/TheLarkInn/aipm/pull/38)) (e4d2c8a)

## [0.3.1] - 2026-03-20

### Bug Fixes
- Add marketplace.json to scaffold and rename starter plugin ([#36](https://github.com/TheLarkInn/aipm/pull/36)) (ae6f1f6)

## [0.3.0] - 2026-03-20

## [0.2.1] - 2026-03-19

## [0.2.0] - 2026-03-19

## [0.1.2] - 2026-03-19

## [0.1.1] - 2026-03-19
