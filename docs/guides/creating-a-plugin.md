# Creating a Plugin Package

`aipm pack init` scaffolds a new AI plugin package with an `aipm.toml` manifest and a conventional directory layout. Use it when you want to create a plugin to share with your team or publish.

## Quick start

```bash
mkdir my-skill && cd my-skill
aipm pack init
```

When run on a TTY without `--yes`, an interactive wizard prompts for a name and plugin type. If a `.claude-plugin/plugin.json` file exists in the target directory, the wizard pre-fills the name and description from it.


## Auto-detection from plugin.json

When the target directory already contains `.claude-plugin/plugin.json`, `aipm pack init` reads it and pre-fills the interactive wizard:

- **name** — used as the default package name placeholder.
- **description** — used as the default description placeholder.


Explicit flags take precedence: `--name` overrides the detected name. If the file is missing, unreadable, or contains invalid JSON, auto-detection is silently skipped and the wizard falls back to its normal defaults (directory name for the package name, generic placeholder for description).
## Plugin types

| Type | Directory layout | Use case |
|------|-----------------|---------|
| `skill` | `skills/` | Standalone skill (e.g., a `SKILL.md`) |
| `agent` | `agents/` | Subagent definitions |
| `mcp` | `mcp/` | MCP server configuration |
| `hook` | `hooks/` | Tool lifecycle hooks |
| `lsp` | _(none)_ | LSP server configuration |
| `composite` | `skills/`, `agents/`, `hooks/` | Bundle of multiple artifact types |

The default type is `composite`.

## Non-interactive usage

Pass `--yes` to accept defaults, or supply flags directly:

```bash
# Use directory name as package name, default type (composite)
aipm pack init --yes

# Specify name and type
aipm pack init --name my-linter --type skill

# Initialize in a specific directory
aipm pack init --name @org/my-agent --type agent ./plugins/my-agent
```

## What gets created

For a `skill` package named `my-linter`:

```
my-linter/
  aipm.toml          # manifest
  skills/
    .gitkeep
```

For a `composite` package named `my-toolkit`:

```
my-toolkit/
  aipm.toml
  skills/
    .gitkeep
  agents/
    .gitkeep
  hooks/
    .gitkeep
```

The generated `aipm.toml`:

```toml
[package]
name = "my-linter"
version = "0.1.0"
type = "skill"
```

### The `.claude-plugin/plugin.json` manifest

`aipm pack init` creates the plugin source package. When a plugin is installed into a workspace or migrated with `aipm migrate`, `aipm` looks for a `.claude-plugin/plugin.json` in the plugin directory to identify it.

For plugins created with `aipm init` (workspace init) or `aipm migrate`, this file is generated automatically with all required fields. For source packages you plan to distribute, create `.claude-plugin/plugin.json` manually alongside your `aipm.toml`:

```json
{
  "name": "my-linter",
  "description": "Runs project-specific lint checks",
  "version": "0.1.0",
  "author": {
    "name": "Your Name",
    "email": "you@example.com"
  },
  "skills": "./skills/"
}
```

> **Note:** A future `aipm publish` command will generate `plugin.json` automatically from `aipm.toml`. Until then, create it manually to avoid [`plugin/missing-manifest`](../rules/plugin/missing-manifest.md) lint errors.

## Package name rules

Package names must be:

- Lowercase alphanumeric characters and hyphens only
- Optionally scoped: `@org/name`
- No leading hyphens, spaces, or uppercase letters

Valid examples: `my-plugin`, `ci-tools`, `@acme/code-review`

## Next steps after scaffolding

1. **Add your content** — place `SKILL.md` files under `skills/<name>/`, agents under `agents/`, etc.
2. **Edit the manifest** — add `description`, `engines`, `files`, and `[dependencies]` as needed:

    ```toml
    [package]
    name = "my-linter"
    version = "0.1.0"
    type = "skill"
    description = "Runs project-specific lint checks"
    engines = ["claude", "copilot"]
    files = ["skills/"]
    ```

3. **Lint your plugin** — run `aipm lint` to check for quality issues.
4. **Link for local testing** — in a consuming project, run `aipm link ../my-linter` to test without publishing.
5. **Publishing** — `aipm publish` is planned but not yet implemented. Track at [#6](https://github.com/TheLarkInn/aipm/issues/6).

## Flag reference

```
aipm pack init [OPTIONS] [DIR]
```

| Flag | Description |
|------|-------------|
| `-y, --yes` | Skip interactive prompts, use defaults |
| `--name <NAME>` | Package name (overrides auto-detected name; defaults to directory name) |
| `--type <TYPE>` | Plugin type: `skill`, `agent`, `mcp`, `hook`, `lsp`, `composite` |
| `--marketplace` | Scan a local marketplace directory and initialize each plugin subdirectory lacking an `aipm.toml` |

See also: [`aipm pack init`](../../README.md#aipm-pack-init), [Manifest format](../../README.md#manifest-format-aipmtoml), [`docs/guides/local-development.md`](./local-development.md).
