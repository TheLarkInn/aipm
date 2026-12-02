# plugin/runtime-requirements

**Severity:** error
**Fixable:** No

Validates the `[environment]` section of `aipm.toml` manifests. Each field is checked for correct type and value:

| Field | Type | Validation |
|-------|------|------------|
| `environment.runtime.<name>` | table of `key = "version"` | Each value must be a non-empty string containing a valid [semver requirement](https://docs.rs/semver/latest/semver/struct.VersionReq.html) |
| `environment.aipm` | string | Must be a non-empty valid semver requirement |
| `environment.requires` | array of strings | Each entry must be a non-empty string |
| `environment.platforms` | array of strings | Each entry should be a known platform (`windows`, `linux`, `macos`) |

> **Note:** Invalid `runtime`, `aipm`, and `requires` values produce **error**-severity diagnostics. Unknown `platforms` values produce **warning**-severity diagnostics.

## Examples

### Incorrect — invalid semver and unknown platform

```toml
[environment]
aipm = "bad!version"
requires = ["git", ""]
platforms = ["linux", "freebsd"]

[environment.runtime]
node = "not_valid!!"
```

### Correct

```toml
[environment]
aipm = ">=0.5.0"
requires = ["git", "node"]
platforms = ["linux", "macos"]

[environment.runtime]
node = ">=18.0.0"
python = "^3.10"
```

## How to fix

- **`environment.runtime` values:** Use valid semver requirement strings (e.g. `">=18.0.0"`, `"^3.10"`, `"~1.0"`).
- **`environment.aipm`:** Specify a valid semver requirement for the minimum `aipm` version (e.g. `">=0.5.0"`).
- **`environment.requires`:** List non-empty tool names that must be available at runtime.
- **`environment.platforms`:** Use known platform identifiers: `windows`, `linux`, `macos`.

## See also

- [plugin/required-fields](required-fields.md) — validates required fields in `plugin.json`
- [Engine & Platform Compatibility](../../guides/engine-platform-compatibility.md) — declaring supported AI tools and operating systems
- [Using `aipm lint`](../../guides/lint.md) — CLI reference for running the lint system
- [Configuring lint](../../guides/configuring-lint.md) — override rule severity or suppress rules per path
