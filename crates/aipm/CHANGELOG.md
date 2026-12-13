# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

## [0.26.1] - 2026-12-13

### Testing
- Fix stale lint_config_severity_override assertion ([#7169](https://github.com/TheLarkInn/aipm/pull/7169)) (2b727aa)

## [0.26.0] - 2026-12-07

### Bug Fixes
- Move suite to aipm crate and exit non-zero on failure ([#6717](https://github.com/TheLarkInn/aipm/pull/6717)) ([#6927](https://github.com/TheLarkInn/aipm/pull/6927)) (25943b5)
- Redirect install/update to workspace root from member subdirs ([#6929](https://github.com/TheLarkInn/aipm/pull/6929)) (b6963ff)
- Generate copilot settings.json with correct 'local' source type ([#852](https://github.com/TheLarkInn/aipm/pull/852)) ([#6947](https://github.com/TheLarkInn/aipm/pull/6947)) (985df3f)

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
- Add cargo-binstall metadata ([#6940](https://github.com/TheLarkInn/aipm/pull/6940)) (05ea119)
- Auto-run aipm init when .ai/ is missing ([#853](https://github.com/TheLarkInn/aipm/pull/853)) ([#6949](https://github.com/TheLarkInn/aipm/pull/6949)) (522fd5d)
- Implement dependency resolution BDD scenarios ([#1](https://github.com/TheLarkInn/aipm/pull/1)) ([#7005](https://github.com/TheLarkInn/aipm/pull/7005)) (2645532)
- Enable dependencies/features.feature BDD scenarios ([#7009](https://github.com/TheLarkInn/aipm/pull/7009)) (16f1430)
- Write marketplace.json and plugin.json under .plugin/ for Copilot sources ([#7086](https://github.com/TheLarkInn/aipm/pull/7086)) (41888b0)
- Enable registry install feature (23 BDD scenarios) ([#7122](https://github.com/TheLarkInn/aipm/pull/7122)) (fba4535)

### Performance
- Extract lsp module into libaipm feature and drop dev debuginfo ([#7135](https://github.com/TheLarkInn/aipm/pull/7135)) (ee9749b)
- Extract lsp module into libaipm feature and drop dev debuginfo ([#7137](https://github.com/TheLarkInn/aipm/pull/7137)) (83b559d)

### Testing
- Cover serde_json error conversion without unreachable branch ([#6960](https://github.com/TheLarkInn/aipm/pull/6960)) (3bf8de6)

### Lodestone
- Fix-clippy-rust-1-100 ([#6679](https://github.com/TheLarkInn/aipm/pull/6679)) (45a3b79)

## [0.25.1] - 2026-08-14

### Documentation
- Update CHANGELOG and README for v0.25.0 ([#884](https://github.com/TheLarkInn/aipm/pull/884)) (80bd042)

## [0.25.0] - 2026-05-11

### Documentation
- Add `.github/copilot-instructions.md` to README `aipm lint` and `aipm lsp` file pattern lists ([#835](https://github.com/TheLarkInn/aipm/pull/835)) (c98c68d)
- Fix Copilot skill layouts in README and rule count in configuring-lint ([#836](https://github.com/TheLarkInn/aipm/pull/836)) (a495874)
- Fix `libaipm-engine-spec` helper function signatures in README ([#846](https://github.com/TheLarkInn/aipm/pull/846)) (39a75aa)

### Features
- Make aipm init idempotent over existing artifacts ([#850](https://github.com/TheLarkInn/aipm/pull/850)) ([#861](https://github.com/TheLarkInn/aipm/pull/861)) (4987783)

### Testing
- Cover non-UTF-8 path component branch in derive_summary_sources (2001835)
- Cover non-Normal path component branch in derive_summary_sources (f04c869)
- Cover derive_summary_sources uncovered branches (4e7a027)

### Features
- `aipm init` no longer fails when `aipm.toml` or `.ai/` already exist. The wizard now reuses them and continues — surfacing `Using existing aipm.toml in <dir>` and `Using existing .ai/ marketplace in <dir>` on stdout. With `--engine claude,copilot`, init writes the engine-appropriate `marketplace.json` for every selected engine and prints `Wrote <Engine> marketplace manifest at <path>` per engine ([#850](https://github.com/TheLarkInn/aipm/issues/850)).
- `cmd_init` gains four new stdout messages for the new `InitAction` variants: `Using existing aipm.toml`, `Using existing .ai/ marketplace`, `Wrote <Engine> marketplace manifest at <path>`, and `Found existing <Engine> marketplace manifest at <path>` ([#850](https://github.com/TheLarkInn/aipm/issues/850)).

### Breaking Changes
- `aipm init` over a directory that already contains `aipm.toml` or `.ai/` previously exited non-zero. It now exits zero. Scripts using `aipm init || ...` to detect prior initialisation must inspect stdout for the `Using existing X` messages instead ([#850](https://github.com/TheLarkInn/aipm/issues/850)).
- A pre-existing `aipm.toml` that fails to parse or validate now produces a typed `existing manifest at <path> is invalid: <reason>` error (previously a generic "already initialized" message).

## [0.24.2] - 2026-05-07

### Documentation
- Add `libaipm-engine-spec` crate reference to README ([#809](https://github.com/TheLarkInn/aipm/pull/809)) (180fd96)
- Fix `VALID_TOOLS` type and description in `libaipm-engine-spec` reference table ([#815](https://github.com/TheLarkInn/aipm/pull/815)) (e3508d7)

### Testing
- Cover migrate --no-summary branch in main.rs (36795b2)
- Cover format_steps MultiSelect min_selections > 0 branch (fd8f94d)

## [0.24.1] - 2026-05-06

### Testing
- Cover defensive branches in decode_engine_multi_select (2cbb36b)

## [0.24.0] - 2026-05-05

### Features
- Engine API schema source-of-truth (libaipm-engine-spec crate) ([#771](https://github.com/TheLarkInn/aipm/pull/771)) (14a7f4f)

## [0.23.1] - 2026-05-04

## [0.23.0] - 2026-05-01

### Documentation
- Add NuGet installation guide and update CHANGELOG for v0.22.4 ([#702](https://github.com/TheLarkInn/aipm/pull/702)) (fbb0eca)

### Testing
- Cover cmd_lint text/color branches and fix lockfile assertion short-circuits (8a9d094)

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
- Cover apply_rule_diagnostics branches in lint/mod.rs (d6624b0)
- Cover load_lint_config 'allow' string override branch (473dcc8)
- Cover ci-github and ci-azure reporter branches in cmd_lint (6b6a883)
- Cover cmd_lint error path and string severity config override (fa0ae63)
- Cover lint_file_diagnostics Err branch (855ea47)

## [0.22.3] - 2026-04-20

### Documentation
- Add `--engine both` example to README `aipm make plugin` section ([#546](https://github.com/TheLarkInn/aipm/pull/546)) (c4c394e)
- Fix incorrect marketplace directory path in README `aipm init` section ([#567](https://github.com/TheLarkInn/aipm/pull/567)) (22c161f)

### Features
- Enrich Azure DevOps reporter for developer/agent troubleshooting ([#604](https://github.com/TheLarkInn/aipm/pull/604)) (29ed709)

### Testing
- Cover marketplace must_parse error branch and diamond dependency resolution (ea0f7c6)
- Cover cmd_uninstall_global branches via CLI integration tests (55deae0)
- Cover non-global 'uninstall' branch in CLI handler (0818ede)
- Cover day_of_year_to_month_day overflow fallback and agent detector empty-entry path (68f6de5)
- Cover unsupported-feature branch in cmd_make_plugin (bfaf8d0)
- Add coverage for global ignore_paths, resolve_dir dot, and lint source validation (4f2ecb4)
- Cover !yes branch in cmd_make_plugin (1b1d3f8)
- Cover cmd_uninstall_global success path (1b7260f)
- Cover resolve_plugins_dir branches for workspace and plugins_dir (1a5e85f)
- Cover engine-specific uninstall branches in cmd_uninstall_global (cc48b9a)

## [0.22.2] - 2026-04-15

### Testing
- Cover MultiSelect format_steps and marketplace-only resolve_defaults (34f896b)

## [0.22.1] - 2026-04-14

### Documentation
- Add `aipm make plugin` command documentation ([#513](https://github.com/TheLarkInn/aipm/pull/513)) (7813296)
- Add `aipm update` guide and lockfile semantics reference ([#508](https://github.com/TheLarkInn/aipm/pull/508)) (2b94a6c)
- Add `make` to README command table and missing `See also` links ([#516](https://github.com/TheLarkInn/aipm/pull/516)) (8506b00)
- Fix init paths, registry caveat, aipm-pack note, and roadmap status markers ([#517](https://github.com/TheLarkInn/aipm/pull/517)) (49a36db)

### Features
- Merge aipm-pack into aipm ([#417](https://github.com/TheLarkInn/aipm/pull/417)) ([#522](https://github.com/TheLarkInn/aipm/pull/522)) (eab803d)

## [0.22.0] - 2026-04-14

### Documentation
- Add uninstall guide cross-reference to README `aipm uninstall` section ([#500](https://github.com/TheLarkInn/aipm/pull/500)) (0acf52a)
- Add `generate` and `wizard` modules to libaipm reference table ([#503](https://github.com/TheLarkInn/aipm/pull/503)) (2de0d46)
- Add `aipm init` workspace initialization guide ([#505](https://github.com/TheLarkInn/aipm/pull/505)) (3d38565)

### Features
- Implement `aipm make plugin` foundational scaffolding command ([#363](https://github.com/TheLarkInn/aipm/pull/363)) ([#511](https://github.com/TheLarkInn/aipm/pull/511)) (3440a0f)

## [0.21.1] - 2026-04-14

### Documentation
- Add `instructions/oversized` example to workspace lints in README ([#492](https://github.com/TheLarkInn/aipm/pull/492)) (46c94fb)
- Update README to reflect 18-rule lint coverage and `instructions/oversized` example ([#487](https://github.com/TheLarkInn/aipm/pull/487)) (3c88808)

## [0.21.0] - 2026-04-14

### Refactoring
- DRY Rust architecture — eliminate duplication across workspace ([#494](https://github.com/TheLarkInn/aipm/pull/494)) (1d27d3d)

## [0.20.6] - 2026-04-13

### Bug Fixes
- Add missing `uninstall` to `aipm` module doc comment ([#486](https://github.com/TheLarkInn/aipm/pull/486)) (3ba374f)

## [0.20.5] - 2026-04-13

### Testing
- Cover ws_root != dir branch in cmd_install (6d91f88)

## [0.20.4] - 2026-04-12

### Documentation
- Add instruction file patterns to VS Code LSP document selector ([#466](https://github.com/TheLarkInn/aipm/pull/466)) (8497d8d)

### Testing
- Cover global registry list and update branches in CLI (9ebac2b)

## [0.20.3] - 2026-04-12

## [0.20.2] - 2026-04-12

## [0.20.1] - 2026-04-12

### Testing
- Cover load_lint_config edge-case branches (2a43059)
- Cover load_installed_registry file-exists and load_lint_config non-NotFound IO error branches (063854f)
- Cover ignore-only rule override branch in load_lint_config (396b5b3)

## [0.20.0] - 2026-04-11

### Documentation
- Add missing install guide links to `aipm install` See also section ([#422](https://github.com/TheLarkInn/aipm/pull/422)) (faa0849)
- Fix Claude Code LSP artifact listing in README and add v0.19.7 changelog ([#425](https://github.com/TheLarkInn/aipm/pull/425)) (b81ea0d)

### Features
- Add instructions/oversized rule for instruction file size limits ([#434](https://github.com/TheLarkInn/aipm/pull/434)) (064d377)

### Testing
- Cover --global branches in list and install commands (286c421)

## [0.19.7] - 2026-04-11

### Documentation
- Add VS Code extension guide and aipm lsp command reference ([#411](https://github.com/TheLarkInn/aipm/pull/411)) (8dfd32f)
- Add VS Code extension setup guide and fix project structure ([#412](https://github.com/TheLarkInn/aipm/pull/412)) (9582f5a)
- Add editor schema support section to README ([#419](https://github.com/TheLarkInn/aipm/pull/419)) (d333739)

## [0.19.6] - 2026-04-11

### Testing
- Cover extract_rule_id_at when word starts at column zero (00c074e)
- Cover marketplace_possible=false branches in resolve_workspace_answers (9eb4a5b)
- Cover load_lint_config early returns, reporter validation, plugins_dir fallback, and Policy aliases (d7ce7f6)

## [0.19.5] - 2026-04-10

### Features
- VS Code integration for aipm lint ([#377](https://github.com/TheLarkInn/aipm/pull/377)) ([#384](https://github.com/TheLarkInn/aipm/pull/384)) (2a5103b)

## [0.19.4] - 2026-04-10

### Testing
- Cover wizard Text validate=false/no-help branches and engine marketplace_manifest_path (f764d63)

## [0.19.3] - 2026-04-08

## [0.19.2] - 2026-04-08

## [0.19.1] - 2026-04-07

## [0.19.0] - 2026-04-07

### Documentation
- Add missing guides, docs index, and fix lint path matching docs ([#268](https://github.com/TheLarkInn/aipm/pull/268)) (e55a9fb)
- Cross-link lint.md with configuring-lint.md and README ([#272](https://github.com/TheLarkInn/aipm/pull/272)) (5ddc7c9)
- Fix marketplace spec format and document mp: alias ([#279](https://github.com/TheLarkInn/aipm/pull/279)) (da9ec77)
- Add verbosity & logging guide and complete global flags reference ([#300](https://github.com/TheLarkInn/aipm/pull/300)) (a949eb3)

### Features
- Add marketplace and plugin.json lint rules (#287, #288, #289, #290) ([#296](https://github.com/TheLarkInn/aipm/pull/296)) (bef9f3d)

## [0.18.3] - 2026-04-07

### Documentation
- Add lint configuration guide and workspace.lints README example ([#263](https://github.com/TheLarkInn/aipm/pull/263)) (28b77d6)
- Add `aipm lint` and `aipm migrate` how-to guides ([#266](https://github.com/TheLarkInn/aipm/pull/266)) (d750692)

## [0.18.2] - 2026-04-07

### Documentation
- Document install/update/uninstall/link/unlink/list/lint commands and new libaipm modules ([#244](https://github.com/TheLarkInn/aipm/pull/244)) (fa03dcf)

## [0.18.1] - 2026-04-06

## [0.18.0] - 2026-04-06

### Features
- Plugin acquisition system with multi-source support ([#233](https://github.com/TheLarkInn/aipm/pull/233)) (379a06d)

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

## [0.14.9] - 2026-04-01

## [0.14.8] - 2026-04-01

### Bug Fixes
- Correct GitHub latest release download URL format in README installers ([#171](https://github.com/TheLarkInn/aipm/pull/171)) (99b7ec5)

## [0.14.7] - 2026-04-01

### Features
- Add `aipm lint` command with 12 rules ([#168](https://github.com/TheLarkInn/aipm/pull/168)) (1020f35)

## [0.14.6] - 2026-03-31

## [0.14.5] - 2026-03-31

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

## [0.12.1] - 2026-03-28

## [0.12.0] - 2026-03-28

### Features
- Add --destructive flag and cleanup wizard ([#130](https://github.com/TheLarkInn/aipm/pull/130)) (225dbd0)

## [0.11.6] - 2026-03-28

## [0.11.5] - 2026-03-27

## [0.11.4] - 2026-03-27

## [0.11.3] - 2026-03-27

## [0.11.2] - 2026-03-26

## [0.11.1] - 2026-03-26

### Documentation
- Rewrite README with full API docs, roadmap, and apm comparison ([#105](https://github.com/TheLarkInn/aipm/pull/105)) (1aa3cac)

### Features
- Implement install, update, link, lockfile, registry, and resolver pipeline ([#104](https://github.com/TheLarkInn/aipm/pull/104)) (a75d54e)

## [0.11.0] - 2026-03-26

## [0.10.1] - 2026-03-26

## [0.10.0] - 2026-03-25

### Features
- Add --name flag to customize marketplace name in aipm init ([#71](https://github.com/TheLarkInn/aipm/pull/71)) (e9a4657)

## [0.9.1] - 2026-03-25

### Bug Fixes
- Marketplace.json descriptions match plugin.json during migrate ([#69](https://github.com/TheLarkInn/aipm/pull/69)) (9588c60)

## [0.9.0] - 2026-03-25

## [0.8.2] - 2026-03-24

### Bug Fixes
- Use serde_json/toml serialization in migrate emitter to prevent invalid output ([#65](https://github.com/TheLarkInn/aipm/pull/65)) (d72aed1)

## [0.8.1] - 2026-03-24

## [0.8.0] - 2026-03-24

### Features
- Extend aipm migrate to all .claude/ artifact types ([#61](https://github.com/TheLarkInn/aipm/pull/61)) (10f5be4)

## [0.7.0] - 2026-03-24

### Features
- Suppress plugin manifest generation by default ([#59](https://github.com/TheLarkInn/aipm/pull/59)) (10c5aad)

## [0.6.0] - 2026-03-24

### Features
- Change `aipm migrate` default behavior: when `--source` is omitted, migrations are now discovered **recursively** under the current working directory (searching nested `.claude/` directories) ([#57](https://github.com/TheLarkInn/aipm/pull/57)) (5313d5e)
- Add a new `--max-depth` flag to `aipm migrate` to limit how deep the recursive `.claude/` discovery searches, allowing users to constrain the directories scanned.

## [0.5.0] - 2026-03-23

### Features
- Add aipm migrate command ([#55](https://github.com/TheLarkInn/aipm/pull/55)) (237f240)

## [0.4.3] - 2026-03-23

### Refactoring
- Surgical coverage exclusion for wizard TTY code ([#52](https://github.com/TheLarkInn/aipm/pull/52)) (10cab01)

## [0.4.2] - 2026-03-23

### Features
- Add interactive init wizards with inquire ([#50](https://github.com/TheLarkInn/aipm/pull/50)) (e5b64de)

## [0.4.1] - 2026-03-22

### Documentation
- Add CI and Codecov badges to README ([#48](https://github.com/TheLarkInn/aipm/pull/48)) (df75b44)

## [0.4.0] - 2026-03-22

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
