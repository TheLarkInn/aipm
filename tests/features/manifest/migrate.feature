@p0 @manifest @migrate
Feature: Migrate AI tool configurations into marketplace plugins

  Rule: Skills are migrated as plugins

    Scenario: Migrate a single skill from .claude/skills/
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in "my-project"
      When the user runs "aipm migrate" in "my-project"
      Then the command succeeds
      And a plugin directory exists at ".ai/deploy/" in "my-project"
      And there is no file ".ai/deploy/aipm.toml" in "my-project"
      And a file ".ai/deploy/skills/deploy/SKILL.md" exists in "my-project"
      And the marketplace.json in "my-project" contains plugin "deploy"

    Scenario: Migrate with --manifest generates aipm.toml
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in "my-project"
      When the user runs "aipm migrate --manifest" in "my-project"
      Then the command succeeds
      And the file ".ai/deploy/aipm.toml" in "my-project" contains 'name = "deploy"'
      And the file ".ai/deploy/aipm.toml" in "my-project" contains 'type = "skill"'

    Scenario: Original skill files are preserved after migration
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in "my-project"
      When the user runs "aipm migrate" in "my-project"
      Then a file ".claude/skills/deploy/SKILL.md" exists in "my-project"

    Scenario: Migrated plugins are not auto-enabled
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in "my-project"
      When the user runs "aipm migrate" in "my-project"
      Then the file ".claude/settings.json" in "my-project" does not contain "deploy@local-repo-plugins"

  Rule: Legacy commands are converted to skills

    Scenario: Migrate a legacy command with disable-model-invocation
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a command "review" exists in "my-project"
      When the user runs "aipm migrate" in "my-project"
      Then the file ".ai/review/skills/review/SKILL.md" in "my-project" contains "disable-model-invocation: true"

  Rule: Name conflicts are resolved by renaming

    Scenario: Plugin name conflict triggers auto-rename
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a pre-existing plugin directory "deploy" in "my-project"
      And a skill "deploy" exists in "my-project"
      When the user runs "aipm migrate" in "my-project"
      Then a plugin directory exists at ".ai/deploy-renamed-1/" in "my-project"
      And the output contains "renamed"

  Rule: Dry run produces report without side effects

    Scenario: Dry run generates report file
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in "my-project"
      When the user runs "aipm migrate --dry-run" in "my-project"
      Then a file "aipm-migrate-dryrun-report.md" exists in "my-project"
      And no plugin directory exists at ".ai/deploy/" in "my-project"

  Rule: Recursive discovery finds .claude/ in sub-packages

    Scenario: Recursive discovery finds skill in sub-package
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in sub-package "auth" of "my-project"
      When the user runs "aipm migrate" in "my-project"
      Then the command succeeds
      And a plugin directory exists at ".ai/auth/" in "my-project"
      And a file ".ai/auth/skills/deploy/SKILL.md" exists in "my-project"
      And there is no file ".ai/auth/aipm.toml" in "my-project"
      And the marketplace.json in "my-project" contains plugin "auth"

    Scenario: Recursive migrate with --manifest generates aipm.toml
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in sub-package "auth" of "my-project"
      When the user runs "aipm migrate --manifest" in "my-project"
      Then the command succeeds
      And the file ".ai/auth/aipm.toml" in "my-project" contains 'name = "auth"'

    Scenario: Package-scoped plugin merges skills and commands
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in sub-package "auth" of "my-project"
      And a command "review" exists in sub-package "auth" of "my-project"
      When the user runs "aipm migrate" in "my-project"
      Then the command succeeds
      And a plugin directory exists at ".ai/auth/" in "my-project"
      And a file ".ai/auth/skills/deploy/SKILL.md" exists in "my-project"
      And a file ".ai/auth/skills/review/SKILL.md" exists in "my-project"

    Scenario: Explicit --source uses legacy single-path behavior
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in "my-project"
      And a skill "lint" exists in sub-package "auth" of "my-project"
      When the user runs "aipm migrate --source .claude" in "my-project"
      Then the command succeeds
      And a plugin directory exists at ".ai/deploy/" in "my-project"
      And no plugin directory exists at ".ai/auth/" in "my-project"

    Scenario: Recursive dry-run shows discovered directories
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in sub-package "auth" of "my-project"
      When the user runs "aipm migrate --dry-run" in "my-project"
      Then the command succeeds
      And a file "aipm-migrate-dryrun-report.md" exists in "my-project"
      And the file "aipm-migrate-dryrun-report.md" in "my-project" contains "Recursive discovery"
      And no plugin directory exists at ".ai/auth/" in "my-project"

  Rule: Source files can be removed after migration

    Scenario: --destructive removes migrated skill source files
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in "my-project"
      When the user runs "aipm migrate --destructive" in "my-project"
      Then the command succeeds
      And a plugin directory exists at ".ai/deploy/" in "my-project"
      And there is no file ".claude/skills/deploy/SKILL.md" in "my-project"

    Scenario: --destructive preserves settings.json
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in "my-project"
      And a hooks config exists in "my-project"
      When the user runs "aipm migrate --destructive" in "my-project"
      Then the command succeeds
      And a file ".claude/settings.json" exists in "my-project"

    Scenario: Without --destructive source files are preserved in non-TTY
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in "my-project"
      When the user runs "aipm migrate" in "my-project"
      Then a file ".claude/skills/deploy/SKILL.md" exists in "my-project"

    Scenario: --destructive with --dry-run shows cleanup plan
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in "my-project"
      When the user runs "aipm migrate --dry-run --destructive" in "my-project"
      Then a file "aipm-migrate-dryrun-report.md" exists in "my-project"
      And the file "aipm-migrate-dryrun-report.md" in "my-project" contains "Cleanup Plan"
      And a file ".claude/skills/deploy/SKILL.md" exists in "my-project"

    Scenario: --destructive in recursive mode cleans all discovered sources
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in sub-package "auth" of "my-project"
      And a skill "lint" exists in "my-project"
      When the user runs "aipm migrate --destructive" in "my-project"
      Then the command succeeds
      And there is no file ".claude/skills/lint/SKILL.md" in "my-project"

  Rule: Other files are reported and migrated

    Scenario: Dry run reports unclassified files with warnings
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in "my-project"
      And an unclaimed file "README.md" exists in ".claude" of "my-project"
      When the user runs "aipm migrate --dry-run --source .claude" in "my-project"
      Then a file "aipm-migrate-dryrun-report.md" exists in "my-project"
      And the file "aipm-migrate-dryrun-report.md" in "my-project" contains "Other Files"
      And the file "aipm-migrate-dryrun-report.md" in "my-project" contains "README.md"

    Scenario: Unassociated files reported during live migration
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a skill "deploy" exists in "my-project"
      And an unclaimed file "README.md" exists in ".claude" of "my-project"
      When the user runs "aipm migrate" in "my-project"
      Then the command succeeds

  Rule: Copilot CLI default path (.github/copilot/) is discovered

    Scenario: Migrate a skill from .github/copilot/ (default copilot path)
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a copilot skill "deploy" exists in "my-project"
      When the user runs "aipm migrate --source .github" in "my-project"
      Then the command succeeds
      And a plugin directory exists at ".ai/deploy/" in "my-project"
      And a file ".ai/deploy/skills/deploy/SKILL.md" exists in "my-project"

    Scenario: Dry run finds skills in .github/copilot/ (default copilot path)
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a copilot skill "deploy" exists in "my-project"
      When the user runs "aipm migrate --dry-run --source .github" in "my-project"
      Then the command succeeds
      And a file "aipm-migrate-dryrun-report.md" exists in "my-project"
      And the file "aipm-migrate-dryrun-report.md" in "my-project" contains "deploy"

  Rule: Copilot CLI nested skills layout (.github/copilot/skills/) is discovered

    # Issue #725 — the customer ships their Copilot CLI skills under
    # `.github/copilot/skills/<name>/SKILL.md`. The unified discovery
    # path picks this up; the legacy detector does not.

    Scenario: Migrate skills from .github/copilot/skills/
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a copilot nested skill "skill-alpha" exists in "my-project"
      And a copilot nested skill "skill-beta" exists in "my-project"
      And a copilot nested skill "skill-gamma" exists in "my-project"
      When the user runs "aipm migrate --source .github" in "my-project"
      Then the command succeeds
      And a plugin directory exists at ".ai/skill-alpha/" in "my-project"
      And a plugin directory exists at ".ai/skill-beta/" in "my-project"
      And a plugin directory exists at ".ai/skill-gamma/" in "my-project"
      And a file ".ai/skill-alpha/skills/skill-alpha/SKILL.md" exists in "my-project"
      And a file ".ai/skill-beta/skills/skill-beta/SKILL.md" exists in "my-project"
      And a file ".ai/skill-gamma/skills/skill-gamma/SKILL.md" exists in "my-project"
      And the marketplace.json in "my-project" contains plugin "skill-alpha"
      And the marketplace.json in "my-project" contains plugin "skill-beta"
      And the marketplace.json in "my-project" contains plugin "skill-gamma"

    Scenario: Recursive migrate finds nested .github/copilot/skills/
      Given an empty directory "my-project"
      And a workspace initialized in "my-project"
      And a copilot nested skill "skill-alpha" exists in "my-project"
      And a copilot nested skill "skill-beta" exists in "my-project"
      And a copilot nested skill "skill-gamma" exists in "my-project"
      When the user runs "aipm migrate" in "my-project"
      Then the command succeeds
      And a plugin directory exists at ".ai/skill-alpha/" in "my-project"
      And a plugin directory exists at ".ai/skill-beta/" in "my-project"
      And a plugin directory exists at ".ai/skill-gamma/" in "my-project"
      And the marketplace.json in "my-project" contains plugin "skill-alpha"
      And the marketplace.json in "my-project" contains plugin "skill-beta"
      And the marketplace.json in "my-project" contains plugin "skill-gamma"

  Rule: Auto-init when marketplace is missing

    Scenario: Migrate auto-runs aipm init when .ai/ is missing
      Given an empty directory "my-project"
      And a skill "deploy" exists in "my-project"
      When the user runs "aipm migrate --source .claude" in "my-project"
      Then the command succeeds
      And a plugin directory exists at ".ai/deploy/" in "my-project"
