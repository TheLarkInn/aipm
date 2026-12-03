@p1 @environment
Feature: Host versioning declarations
  As a plugin author,
  I want to declare which AI host tools (and versions) my plugin is compatible with,
  so that consumers are warned (or blocked) when host tools ship breaking changes.

  Rule: Declare compatible hosts

    Scenario: Declare compatible host tools in manifest
      Given a manifest with:
        """toml
        [environment.hosts]

        [environment.hosts.claude]
        version = ">=4.0.0"

        [environment.hosts.copilot]
        version = ">=1.90.0"
        """
      When the user runs "aipm validate"
      Then the declared hosts include "claude" and "copilot"

    Scenario: Declare minimum host tool version
      Given a manifest with:
        """toml
        [environment.hosts]

        [environment.hosts.claude]
        version = ">=4.0.0"
        """
      And the active host is "claude" at version "4.1.0"
      When the user runs "aipm install"
      Then host compatibility is "ok" for "claude"

    Scenario: Warn when host version is below minimum
      Given a manifest with:
        """toml
        [environment.hosts]

        [environment.hosts.claude]
        version = ">=4.0.0"
        """
      And the active host is "claude" at version "3.5.0"
      When the user runs "aipm install"
      Then a warning is displayed: "host claude version 3.5.0 does not satisfy >=4.0.0"

    Scenario: Fail hard on incompatible host version in strict mode
      Given a manifest with:
        """toml
        [environment.hosts]
        strict = true

        [environment.hosts.claude]
        version = ">=4.0.0"
        """
      And the active host is "claude" at version "3.5.0"
      When the user runs "aipm install"
      Then the command fails with "host claude version 3.5.0 does not satisfy >=4.0.0"

    Scenario: Install succeeds when host satisfies declared version range
      Given a manifest with:
        """toml
        [environment.hosts]

        [environment.hosts.copilot]
        version = ">=1.90.0"
        """
      And the active host is "copilot" at version "1.95.0"
      When the user runs "aipm install"
      Then host compatibility is "ok" for "copilot"

    Scenario Outline: Host tool version constraints
      Given a manifest declaring host "<host>" with version "<constraint>"
      And the active host is "<host>" at version "<installed>"
      When the user runs "aipm install"
      Then host compatibility is "<result>" for "<host>"

      Examples:
        | host     | constraint | installed | result  |
        | claude   | >=4.0.0    | 4.0.0     | ok      |
        | claude   | >=4.0.0    | 3.9.0     | warning |
        | copilot  | ^1.90.0    | 1.95.0    | ok      |
        | cursor   | >=0.45.0   | 0.44.0    | warning |

  Rule: Host-agnostic packages

    Scenario: Package without host declarations is host-agnostic
      Given a manifest with:
        """toml
        [environment]
        requires = ["git"]
        """
      And the active host is "claude" at version "4.0.0"
      When the user runs "aipm install"
      Then no host compatibility findings are reported

    Scenario: Wildcard host version accepts any version
      Given a manifest with:
        """toml
        [environment.hosts]

        [environment.hosts.windsurf]
        version = "*"
        """
      And the active host is "windsurf" at version "0.1.0"
      When the user runs "aipm install"
      Then host compatibility is "ok" for "windsurf"

  Rule: Actionable diagnostics

    Scenario: Unrecognized host tool name produces actionable warning
      Given a manifest with:
        """toml
        [environment.hosts]

        [environment.hosts.unknown-editor]
        version = ">=1.0.0"
        """
      When the user runs "aipm validate"
      Then a warning is displayed: "unrecognized host tool: unknown-editor"

  Rule: Doctor and publish integration

    Scenario: Doctor command reports host compatibility status
      Given a manifest with:
        """toml
        [environment.hosts]

        [environment.hosts.claude]
        version = ">=4.0.0"
        """
      And the active host is "claude" at version "4.1.0"
      When the user runs "aipm doctor"
      Then the doctor report includes host compatibility for "claude"

    Scenario: Host compatibility metadata is included on publish
      Given a manifest with:
        """toml
        [environment.hosts]

        [environment.hosts.claude]
        version = ">=4.0.0"

        [environment.hosts.copilot]
        version = ">=1.90.0"
        """
      When the user runs "aipm pack"
      Then the publish metadata includes host compatibility for "claude" and "copilot"

    Scenario: Registry search filters by compatible host
      Given a registry with packages:
        | name       | hosts           |
        | plugin-a   | claude,copilot  |
        | plugin-b   | cursor          |
        | plugin-c   |                 |
      When the user searches for packages compatible with host "claude"
      Then the results include "plugin-a"
      And the results include "plugin-c"
      And the results do not include "plugin-b"
