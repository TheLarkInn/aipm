//! Emitter: converts detected artifacts into plugin directories under `.ai/`.

use std::collections::HashSet;
use std::hash::BuildHasher;
use std::path::Path;

use crate::fs::Fs;
use crate::workspace_init::write_file;

use super::{Action, Artifact, ArtifactKind, ArtifactMetadata, Error, OtherFile};

use std::path::PathBuf;

/// Validate that a name is a safe single path segment (no traversal, no separators).
fn is_safe_path_segment(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !Path::new(name).is_absolute()
}

/// Emit a single artifact as a plugin directory.
///
/// Returns the final plugin name (may differ from artifact name if renamed)
/// and the list of actions taken.
pub fn emit_plugin<S: BuildHasher>(
    artifact: &Artifact,
    ai_dir: &Path,
    existing_names: &HashSet<String, S>,
    rename_counter: &mut u32,
    manifest: bool,
    metadata_dir: &str,
    fs: &dyn Fs,
) -> Result<(String, Vec<Action>), Error> {
    let mut actions = Vec::new();

    // Validate artifact name to prevent path traversal
    if !is_safe_path_segment(&artifact.name) {
        actions.push(Action::Skipped {
            name: artifact.name.clone(),
            reason: format!(
                "unsafe artifact name '{}': must be a single path segment without separators or '..'",
                artifact.name
            ),
        });
        return Ok((artifact.name.clone(), actions));
    }

    // 1. Resolve name (handle conflicts)
    let plugin_name =
        resolve_plugin_name(&artifact.name, existing_names, rename_counter, &mut actions);

    let plugin_dir = ai_dir.join(&plugin_name);

    // 2. Create directory structure
    fs.create_dir_all(&plugin_dir)?;
    fs.create_dir_all(&plugin_dir.join(metadata_dir))?;

    // 3. Handle artifact types
    match artifact.kind {
        ArtifactKind::Skill => {
            fs.create_dir_all(&plugin_dir.join("skills").join(&artifact.name))?;
            emit_skill_files(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::Command => {
            fs.create_dir_all(&plugin_dir.join("skills").join(&artifact.name))?;
            emit_command_as_skill(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::Agent => {
            emit_agent_files(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::McpServer => {
            emit_mcp_config(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::Hook => {
            emit_hooks_config(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::OutputStyle => {
            emit_output_style(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::LspServer => {
            emit_lsp_config(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::Extension => {
            emit_extension_files(artifact, &plugin_dir, fs)?;
        },
    }

    // 4. Copy referenced scripts, preserving relative path structure
    if !artifact.referenced_scripts.is_empty() {
        copy_referenced_scripts(artifact, &plugin_dir, fs)?;
    }

    // 5. Extract hooks (if any) into hooks/hooks.json (for skill/command artifacts with hooks)
    if let Some(ref hooks_yaml) = artifact.metadata.hooks {
        if artifact.kind != ArtifactKind::Hook {
            let hooks_dir = plugin_dir.join("hooks");
            fs.create_dir_all(&hooks_dir)?;
            let hooks_json = convert_hooks_yaml_to_json(hooks_yaml);
            write_file(&hooks_dir.join("hooks.json"), &hooks_json, fs)?;
        }
    }

    // 6. Generate aipm.toml (only when --manifest is requested)
    if manifest {
        let manifest_toml = generate_plugin_manifest(artifact, &plugin_name);
        write_file(&plugin_dir.join("aipm.toml"), &manifest_toml, fs)?;
    }

    // 7. Generate .claude-plugin/plugin.json
    let plugin_json = generate_plugin_json(&plugin_name, &artifact.metadata, &artifact.kind);
    write_file(&plugin_dir.join(metadata_dir).join("plugin.json"), &plugin_json, fs)?;

    actions.push(Action::PluginCreated {
        name: plugin_name.clone(),
        source: artifact.source_path.clone(),
        plugin_type: artifact.kind.to_type_string().to_string(),
        source_is_dir: artifact.kind == ArtifactKind::Skill,
    });

    Ok((plugin_name, actions))
}

/// Copy skill files from artifact source to plugin directory, rewriting paths.
/// Excludes files under `scripts/` that are also in `referenced_scripts` to avoid
/// duplicates (those are copied to the plugin root `scripts/` directory separately).
fn emit_skill_files(artifact: &Artifact, plugin_dir: &Path, fs: &dyn Fs) -> Result<(), Error> {
    let scripts_prefix = Path::new("scripts");
    let referenced: HashSet<&Path> =
        artifact.referenced_scripts.iter().map(PathBuf::as_path).collect();

    for file in &artifact.files {
        // Skip files that are referenced scripts — they're copied to the root scripts/ dir
        if file.starts_with(scripts_prefix) && referenced.contains(file.as_path()) {
            continue;
        }

        let source = artifact.source_path.join(file);
        let dest = plugin_dir.join("skills").join(&artifact.name).join(file);
        if let Some(parent) = dest.parent() {
            fs.create_dir_all(parent)?;
        }
        if !fs.is_file(&source) {
            tracing::warn!(
                path = %source.display(),
                "skipping non-regular file during skill file migration"
            );
            continue;
        }
        let content = fs.read_to_string(&source).map_err(|e| {
            Error::Io(std::io::Error::new(e.kind(), format!("reading {}: {e}", source.display())))
        })?;

        let final_content =
            if file_is_skill_md(file) { rewrite_skill_dir_paths(&content) } else { content };

        fs.write_file(&dest, final_content.as_bytes()).map_err(|e| {
            Error::Io(std::io::Error::new(e.kind(), format!("writing {}: {e}", dest.display())))
        })?;
    }
    Ok(())
}

/// Convert a command artifact into a skill within the plugin directory.
fn emit_command_as_skill(artifact: &Artifact, plugin_dir: &Path, fs: &dyn Fs) -> Result<(), Error> {
    let skill_md_path = plugin_dir.join("skills").join(&artifact.name).join("SKILL.md");

    // Read the original command content
    let content = fs.read_to_string(&artifact.source_path).map_err(|e| {
        Error::Io(std::io::Error::new(
            e.kind(),
            format!("reading command {}: {e}", artifact.source_path.display()),
        ))
    })?;

    // Wrap with frontmatter if not present, or add disable-model-invocation
    let skill_content = if content.trim_start().starts_with("---") {
        // Has frontmatter — inject disable-model-invocation
        inject_disable_model_invocation(&content)
    } else {
        // No frontmatter — wrap with new frontmatter
        format!("---\nname: {}\ndisable-model-invocation: true\n---\n{}", artifact.name, content)
    };

    fs.write_file(&skill_md_path, skill_content.as_bytes())?;
    Ok(())
}

/// Inject `disable-model-invocation: true` into existing frontmatter.
/// If the key already exists, rewrites its value to `true` instead of duplicating.
fn inject_disable_model_invocation(content: &str) -> String {
    let trimmed = content.trim_start();
    if !trimmed.starts_with("---") {
        return content.to_string();
    }

    let after_first = &trimmed[3..];
    let rest = after_first.trim_start_matches(['\r', '\n']);
    rest.find("\n---").map_or_else(
        || content.to_string(),
        |pos| {
            let yaml_block = &rest[..pos];
            let after_closing = &rest[pos + 4..]; // skip \n---

            // Check if key already exists and rewrite it; otherwise append
            let mut found_key = false;
            let mut new_yaml = String::new();
            for line in yaml_block.lines() {
                let trimmed_line = line.trim_start();
                if trimmed_line.starts_with("disable-model-invocation:") {
                    let indent_len = line.len() - trimmed_line.len();
                    let indent = &line[..indent_len];
                    new_yaml.push_str(indent);
                    new_yaml.push_str("disable-model-invocation: true\n");
                    found_key = true;
                } else {
                    new_yaml.push_str(line);
                    new_yaml.push('\n');
                }
            }
            if !found_key {
                new_yaml.push_str("disable-model-invocation: true\n");
            }

            format!("---\n{new_yaml}---{after_closing}")
        },
    )
}

/// Resolve plugin name, auto-renaming on conflict.
pub fn resolve_plugin_name<S: BuildHasher>(
    name: &str,
    existing: &HashSet<String, S>,
    counter: &mut u32,
    actions: &mut Vec<Action>,
) -> String {
    if !existing.contains(name) {
        return name.to_string();
    }

    *counter += 1;
    let new_name = format!("{name}-renamed-{counter}");
    actions.push(Action::Renamed {
        original_name: name.to_string(),
        new_name: new_name.clone(),
        reason: format!("plugin '{name}' already exists in .ai/"),
    });
    new_name
}

/// Emit a single artifact as a plugin with a pre-resolved name.
///
/// Similar to `emit_plugin` but the name is already resolved (no rename logic).
/// Used by the recursive migration path where names are pre-resolved sequentially.
pub fn emit_plugin_with_name(
    artifact: &Artifact,
    plugin_name: &str,
    ai_dir: &Path,
    manifest: bool,
    metadata_dir: &str,
    fs: &dyn Fs,
) -> Result<Vec<Action>, Error> {
    let mut actions = Vec::new();

    if !is_safe_path_segment(plugin_name) {
        actions.push(Action::Skipped {
            name: plugin_name.to_string(),
            reason: format!(
                "unsafe plugin name '{plugin_name}': must be a single path segment without separators or '..'"
            ),
        });
        return Ok(actions);
    }
    if !is_safe_path_segment(&artifact.name) {
        actions.push(Action::Skipped {
            name: artifact.name.clone(),
            reason: format!(
                "unsafe artifact name '{}': must be a single path segment without separators or '..'",
                artifact.name
            ),
        });
        return Ok(actions);
    }

    let plugin_dir = ai_dir.join(plugin_name);

    fs.create_dir_all(&plugin_dir)?;
    fs.create_dir_all(&plugin_dir.join(metadata_dir))?;

    match artifact.kind {
        ArtifactKind::Skill => {
            fs.create_dir_all(&plugin_dir.join("skills").join(&artifact.name))?;
            emit_skill_files(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::Command => {
            fs.create_dir_all(&plugin_dir.join("skills").join(&artifact.name))?;
            emit_command_as_skill(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::Agent => {
            emit_agent_files(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::McpServer => {
            emit_mcp_config(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::Hook => {
            emit_hooks_config(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::OutputStyle => {
            emit_output_style(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::LspServer => {
            emit_lsp_config(artifact, &plugin_dir, fs)?;
        },
        ArtifactKind::Extension => {
            emit_extension_files(artifact, &plugin_dir, fs)?;
        },
    }

    if !artifact.referenced_scripts.is_empty() {
        copy_referenced_scripts(artifact, &plugin_dir, fs)?;
    }

    if let Some(ref hooks_yaml) = artifact.metadata.hooks {
        if artifact.kind != ArtifactKind::Hook {
            let hooks_dir = plugin_dir.join("hooks");
            fs.create_dir_all(&hooks_dir)?;
            let hooks_json = convert_hooks_yaml_to_json(hooks_yaml);
            write_file(&hooks_dir.join("hooks.json"), &hooks_json, fs)?;
        }
    }

    if manifest {
        let manifest_toml = generate_plugin_manifest(artifact, plugin_name);
        write_file(&plugin_dir.join("aipm.toml"), &manifest_toml, fs)?;
    }

    let plugin_json = generate_plugin_json(plugin_name, &artifact.metadata, &artifact.kind);
    write_file(&plugin_dir.join(metadata_dir).join("plugin.json"), &plugin_json, fs)?;

    actions.push(Action::PluginCreated {
        name: plugin_name.to_string(),
        source: artifact.source_path.clone(),
        plugin_type: artifact.kind.to_type_string().to_string(),
        source_is_dir: artifact.kind == ArtifactKind::Skill,
    });

    Ok(actions)
}

/// Emit a package-scoped plugin containing multiple artifacts.
///
/// All artifacts are placed under a single plugin directory named `plugin_name`.
/// Skills retain their original names as subdirectories under `skills/`.
/// Commands are converted to skills.
pub fn emit_package_plugin(
    plugin_name: &str,
    artifacts: &[Artifact],
    ai_dir: &Path,
    manifest: bool,
    metadata_dir: &str,
    fs: &dyn Fs,
) -> Result<Vec<Action>, Error> {
    let mut actions = Vec::new();

    if !is_safe_path_segment(plugin_name) {
        actions.push(Action::Skipped {
            name: plugin_name.to_string(),
            reason: format!(
                "unsafe plugin name '{plugin_name}': must be a single path segment without separators or '..'"
            ),
        });
        return Ok(actions);
    }

    // Validate all artifact names for path safety
    for artifact in artifacts {
        if !is_safe_path_segment(&artifact.name) {
            actions.push(Action::Skipped {
                name: artifact.name.clone(),
                reason: format!(
                    "unsafe artifact name '{}': must be a single path segment without separators or '..'",
                    artifact.name
                ),
            });
            return Ok(actions);
        }
    }

    let plugin_dir = ai_dir.join(plugin_name);

    fs.create_dir_all(&plugin_dir)?;
    fs.create_dir_all(&plugin_dir.join(metadata_dir))?;

    let emit_result = emit_package_artifacts(artifacts, &plugin_dir, fs)?;

    let has_multiple_types = emit_result.distinct_kind_count > 1;

    // Merge hooks from skill/command artifacts into one hooks.json
    if !emit_result.hooks_yaml_parts.is_empty() {
        let hooks_dir = plugin_dir.join("hooks");
        fs.create_dir_all(&hooks_dir)?;
        let merged_hooks = emit_result.hooks_yaml_parts.join("\n");
        let hooks_json = convert_hooks_yaml_to_json(&merged_hooks);
        write_file(&hooks_dir.join("hooks.json"), &hooks_json, fs)?;
    }

    if manifest {
        let manifest_toml = generate_package_manifest(
            plugin_name,
            artifacts,
            &emit_result.component_paths,
            has_multiple_types,
            !emit_result.hooks_yaml_parts.is_empty(),
        );
        write_file(&plugin_dir.join("aipm.toml"), &manifest_toml, fs)?;
    }

    let first_metadata =
        artifacts.first().map_or_else(ArtifactMetadata::default, |a| a.metadata.clone());
    let all_kinds: Vec<ArtifactKind> = artifacts.iter().map(|a| a.kind.clone()).collect();
    let plugin_json = generate_plugin_json_multi(plugin_name, &first_metadata, &all_kinds);
    write_file(&plugin_dir.join(metadata_dir).join("plugin.json"), &plugin_json, fs)?;

    let plugin_type = if has_multiple_types {
        "composite"
    } else {
        artifacts.first().map_or("composite", |a| a.kind.to_type_string())
    };
    // Record a PluginCreated action for each distinct artifact source path
    // so that --destructive cleanup can remove all migrated sources.
    let mut seen_sources = std::collections::HashSet::new();
    for artifact in artifacts {
        if seen_sources.insert(artifact.source_path.clone()) {
            actions.push(Action::PluginCreated {
                name: plugin_name.to_string(),
                source: artifact.source_path.clone(),
                plugin_type: plugin_type.to_string(),
                source_is_dir: artifact.kind == ArtifactKind::Skill,
            });
        }
    }

    Ok(actions)
}

/// Result of emitting package artifacts: component paths, hooks YAML parts, distinct kind count.
struct PackageEmitResult {
    component_paths: Vec<String>,
    hooks_yaml_parts: Vec<String>,
    distinct_kind_count: usize,
}

/// Emit individual artifacts within a package plugin.
fn emit_package_artifacts(
    artifacts: &[Artifact],
    plugin_dir: &Path,
    fs: &dyn Fs,
) -> Result<PackageEmitResult, Error> {
    let mut all_component_paths = Vec::new();
    let mut merged_hooks_parts = Vec::new();
    let mut distinct_kinds: HashSet<&ArtifactKind> = HashSet::new();

    for artifact in artifacts {
        distinct_kinds.insert(&artifact.kind);

        match artifact.kind {
            ArtifactKind::Skill => {
                fs.create_dir_all(&plugin_dir.join("skills").join(&artifact.name))?;
                emit_skill_files(artifact, plugin_dir, fs)?;
                all_component_paths.push(format!("skills/{}/SKILL.md", artifact.name));
            },
            ArtifactKind::Command => {
                fs.create_dir_all(&plugin_dir.join("skills").join(&artifact.name))?;
                emit_command_as_skill(artifact, plugin_dir, fs)?;
                all_component_paths.push(format!("skills/{}/SKILL.md", artifact.name));
            },
            ArtifactKind::Agent => {
                emit_agent_files(artifact, plugin_dir, fs)?;
                all_component_paths.push(format!("agents/{}.md", artifact.name));
            },
            ArtifactKind::McpServer => {
                emit_mcp_config(artifact, plugin_dir, fs)?;
                all_component_paths.push(".mcp.json".to_string());
            },
            ArtifactKind::Hook => {
                emit_hooks_config(artifact, plugin_dir, fs)?;
                all_component_paths.push("hooks/hooks.json".to_string());
            },
            ArtifactKind::OutputStyle => {
                emit_output_style(artifact, plugin_dir, fs)?;
                all_component_paths.push(format!("{}.md", artifact.name));
            },
            ArtifactKind::LspServer => {
                emit_lsp_config(artifact, plugin_dir, fs)?;
                all_component_paths.push("lsp.json".to_string());
            },
            ArtifactKind::Extension => {
                emit_extension_files(artifact, plugin_dir, fs)?;
                all_component_paths.push(format!("extensions/{}/", artifact.name));
            },
        }

        if !artifact.referenced_scripts.is_empty() {
            copy_referenced_scripts(artifact, plugin_dir, fs)?;
        }

        if artifact.kind != ArtifactKind::Hook {
            if let Some(ref hooks_yaml) = artifact.metadata.hooks {
                merged_hooks_parts.push(hooks_yaml.clone());
            }
        }
    }

    Ok(PackageEmitResult {
        component_paths: all_component_paths,
        hooks_yaml_parts: merged_hooks_parts,
        distinct_kind_count: distinct_kinds.len(),
    })
}

/// Copy agent `.md` file to `agents/<artifact.name>.md` inside the plugin directory.
///
/// The destination filename is always derived from `artifact.name` (not the original
/// filename) so that manifest component paths (`agents/<name>.md`) are consistent.
fn emit_agent_files(artifact: &Artifact, plugin_dir: &Path, fs: &dyn Fs) -> Result<(), Error> {
    let agents_dir = plugin_dir.join("agents");
    fs.create_dir_all(&agents_dir)?;

    // Read from source_path (full path to the .md file)
    let content = fs.read_to_string(&artifact.source_path).map_err(|e| {
        Error::Io(std::io::Error::new(
            e.kind(),
            format!("reading agent {}: {e}", artifact.source_path.display()),
        ))
    })?;
    // Always emit as <artifact.name>.md to match manifest/component paths
    let dest = agents_dir.join(format!("{}.md", artifact.name));
    fs.write_file(&dest, content.as_bytes()).map_err(|e| {
        Error::Io(std::io::Error::new(e.kind(), format!("writing {}: {e}", dest.display())))
    })?;

    Ok(())
}

/// Write MCP config to `.mcp.json` at the plugin root.
///
/// Uses `raw_content` if available, otherwise falls back to reading from `source_path`.
fn emit_mcp_config(artifact: &Artifact, plugin_dir: &Path, fs: &dyn Fs) -> Result<(), Error> {
    let content = match artifact.metadata.raw_content {
        Some(ref c) => c.clone(),
        None => fs.read_to_string(&artifact.source_path).map_err(|e| {
            Error::Io(std::io::Error::new(
                e.kind(),
                format!("reading mcp config {}: {e}", artifact.source_path.display()),
            ))
        })?,
    };
    let dest = plugin_dir.join(".mcp.json");
    fs.write_file(&dest, content.as_bytes()).map_err(|e| {
        Error::Io(std::io::Error::new(e.kind(), format!("writing {}: {e}", dest.display())))
    })?;
    Ok(())
}

/// Write hooks config to `hooks/hooks.json` inside the plugin directory.
///
/// Uses `raw_content` if available, otherwise falls back to reading from `source_path`.
/// Rewrites relative `command` paths in hook handlers to absolute paths.
fn emit_hooks_config(artifact: &Artifact, plugin_dir: &Path, fs: &dyn Fs) -> Result<(), Error> {
    let content = match artifact.metadata.raw_content {
        Some(ref c) => c.clone(),
        None => fs.read_to_string(&artifact.source_path).map_err(|e| {
            Error::Io(std::io::Error::new(
                e.kind(),
                format!("reading hooks config {}: {e}", artifact.source_path.display()),
            ))
        })?,
    };

    // Rewrite relative command paths to absolute paths (Fix #6)
    let rewritten = rewrite_hook_command_paths(&content, &artifact.source_path);

    let hooks_dir = plugin_dir.join("hooks");
    fs.create_dir_all(&hooks_dir)?;
    write_file(&hooks_dir.join("hooks.json"), &rewritten, fs)?;
    Ok(())
}

/// Copy output style `.md` file to the plugin root as `<artifact.name>.md`.
fn emit_output_style(artifact: &Artifact, plugin_dir: &Path, fs: &dyn Fs) -> Result<(), Error> {
    let content = fs.read_to_string(&artifact.source_path).map_err(|e| {
        Error::Io(std::io::Error::new(
            e.kind(),
            format!("reading output style {}: {e}", artifact.source_path.display()),
        ))
    })?;
    let dest = plugin_dir.join(format!("{}.md", artifact.name));
    fs.write_file(&dest, content.as_bytes()).map_err(|e| {
        Error::Io(std::io::Error::new(e.kind(), format!("writing {}: {e}", dest.display())))
    })?;
    Ok(())
}

/// Write LSP config to `lsp.json` at the plugin root.
///
/// Uses `raw_content` if available, otherwise falls back to reading from `source_path`.
fn emit_lsp_config(artifact: &Artifact, plugin_dir: &Path, fs: &dyn Fs) -> Result<(), Error> {
    let content = match artifact.metadata.raw_content {
        Some(ref c) => c.clone(),
        None => fs.read_to_string(&artifact.source_path).map_err(|e| {
            Error::Io(std::io::Error::new(
                e.kind(),
                format!("reading lsp config {}: {e}", artifact.source_path.display()),
            ))
        })?,
    };
    let dest = plugin_dir.join("lsp.json");
    fs.write_file(&dest, content.as_bytes()).map_err(|e| {
        Error::Io(std::io::Error::new(e.kind(), format!("writing {}: {e}", dest.display())))
    })?;
    Ok(())
}

/// Copy extension files into the plugin directory under `extensions/<name>/`.
///
/// Uses `raw_content` for config content if available, and copies all referenced files.
fn emit_extension_files(artifact: &Artifact, plugin_dir: &Path, fs: &dyn Fs) -> Result<(), Error> {
    let ext_dir = plugin_dir.join("extensions").join(&artifact.name);
    fs.create_dir_all(&ext_dir)?;

    // Write raw_content as config.json if available; track the source file name
    // so we skip it in the file-copy loop to avoid overwriting.
    let config_candidates: &[&str] = &[
        "config.json",
        "extension.json",
        "manifest.json",
        "config.yaml",
        "config.yml",
        "extension.yaml",
        "extension.yml",
        "manifest.yaml",
        "manifest.yml",
    ];
    let config_written_from: Option<&Path> =
        if let Some(ref content) = artifact.metadata.raw_content {
            let dest = ext_dir.join("config.json");
            fs.write_file(&dest, content.as_bytes())?;
            // Find which file in artifact.files corresponds to the raw_content source
            artifact.files.iter().find_map(|f| {
                let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if config_candidates.contains(&name) {
                    Some(f.as_path())
                } else {
                    None
                }
            })
        } else {
            None
        };

    // Copy all files from the source directory, skipping the config file already written
    for file in &artifact.files {
        if config_written_from.is_some_and(|cf| cf == file.as_path()) {
            continue;
        }
        let source = artifact.source_path.join(file);
        match fs.read_to_string(&source) {
            Ok(content) => {
                let dest = ext_dir.join(file);
                if let Some(parent) = dest.parent() {
                    fs.create_dir_all(parent)?;
                }
                fs.write_file(&dest, content.as_bytes())?;
            },
            Err(e) => {
                tracing::warn!(
                    path = %source.display(),
                    error = %e,
                    "skipping file that could not be read during migration"
                );
            },
        }
    }

    Ok(())
}

/// Copy referenced scripts to the plugin's `scripts/` directory.
fn copy_referenced_scripts(
    artifact: &Artifact,
    plugin_dir: &Path,
    fs: &dyn Fs,
) -> Result<(), Error> {
    let scripts_dir = plugin_dir.join("scripts");
    fs.create_dir_all(&scripts_dir)?;
    let scripts_root = Path::new("scripts");
    for script in &artifact.referenced_scripts {
        // Normalize the script path: strip leading "./" prefix
        let normalized = script
            .to_string_lossy()
            .strip_prefix("./")
            .map_or_else(|| script.clone(), PathBuf::from);

        // For hook artifacts, resolve against project root (grandparent of settings.json)
        // source_path is .claude/settings.json → parent is .claude/ → parent is project root
        let source = if artifact.kind == ArtifactKind::Hook {
            let project_root = artifact
                .source_path
                .parent() // .claude/
                .and_then(Path::parent); // project root
            project_root.map_or_else(
                || artifact.source_path.join(&normalized),
                |root| root.join(&normalized),
            )
        } else if artifact.source_path.extension().is_some() {
            // File-based artifacts (agents, commands, output styles): resolve scripts
            // against the parent directory of the source file.
            artifact.source_path.parent().map_or_else(
                || artifact.source_path.join(&normalized),
                |parent| parent.join(&normalized),
            )
        } else {
            artifact.source_path.join(&normalized)
        };

        if fs.exists(&source) {
            if !fs.is_file(&source) {
                tracing::warn!(
                    path = %source.display(),
                    "skipping non-regular file during script copy"
                );
                continue;
            }
            // Strip "scripts/" prefix for destination to avoid scripts/scripts/
            let relative = normalized.strip_prefix(scripts_root).unwrap_or(&normalized);
            let dest = scripts_dir.join(relative);
            if let Some(parent) = dest.parent() {
                fs.create_dir_all(parent)?;
            }
            let content = fs.read_to_string(&source).map_err(|e| {
                Error::Io(std::io::Error::new(
                    e.kind(),
                    format!("reading {}: {e}", source.display()),
                ))
            })?;
            fs.write_file(&dest, content.as_bytes()).map_err(|e| {
                Error::Io(std::io::Error::new(e.kind(), format!("writing {}: {e}", dest.display())))
            })?;
        }
    }
    Ok(())
}

/// Copy "other files" into the plugin directory.
///
/// - Associated files: placed at their relative path under the plugin root.
/// - Unassociated files: placed at the plugin root (filename only).
/// - External files: skipped (not copied).
///
/// Returns actions describing what was done.
pub fn emit_other_files(
    other_files: &[OtherFile],
    plugin_dir: &Path,
    fs: &dyn Fs,
) -> Result<Vec<Action>, Error> {
    tracing::trace!(
        count = other_files.len(),
        plugin_dir = %plugin_dir.display(),
        "emitting other files"
    );
    let mut actions = Vec::new();
    let mut used_names: HashSet<String> = HashSet::new();

    for file in other_files {
        if file.is_external {
            // External files are not copied; emit warning action
            if let Some(ref artifact) = file.associated_artifact {
                actions.push(Action::ExternalReferenceDetected {
                    path: file.path.clone(),
                    referenced_by: artifact.clone(),
                });
            }
            continue;
        }

        let dest = if file.associated_artifact.is_some() {
            // Associated: preserve relative path structure
            let dest = plugin_dir.join(&file.relative_path);
            if let Some(parent) = dest.parent() {
                fs.create_dir_all(parent)?;
            }
            dest
        } else {
            // Unassociated: place at plugin root with collision avoidance
            let filename = file.relative_path.file_name().map_or_else(
                || file.relative_path.to_string_lossy().into_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
            let mut final_name = filename.clone();
            let mut counter = 0u32;
            while used_names.contains(&final_name) || fs.exists(&plugin_dir.join(&final_name)) {
                counter += 1;
                if let Some(dot_pos) = filename.rfind('.') {
                    let (stem, ext) = filename.split_at(dot_pos);
                    final_name = format!("{stem}-{counter}{ext}");
                } else {
                    final_name = format!("{filename}-{counter}");
                }
            }
            used_names.insert(final_name.clone());
            plugin_dir.join(&final_name)
        };

        // Copy the file if it exists
        if fs.exists(&file.path) {
            if !fs.is_file(&file.path) {
                tracing::warn!(
                    path = %file.path.display(),
                    "skipping non-regular file during other-file migration"
                );
                continue;
            }
            tracing::trace!(path = %file.path.display(), dest = %dest.display(), "copying other file");
            let content = fs.read_to_string(&file.path).map_err(|e| {
                Error::Io(std::io::Error::new(
                    e.kind(),
                    format!("reading {}: {e}", file.path.display()),
                ))
            })?;
            fs.write_file(&dest, content.as_bytes()).map_err(|e| {
                Error::Io(std::io::Error::new(e.kind(), format!("writing {}: {e}", dest.display())))
            })?;
        }

        actions.push(Action::OtherFileMigrated {
            path: file.path.clone(),
            destination: dest,
            associated_artifact: file.associated_artifact.clone(),
        });
    }

    Ok(actions)
}

/// Generate `aipm.toml` for a package-scoped plugin with multiple artifacts.
fn generate_package_manifest(
    plugin_name: &str,
    artifacts: &[Artifact],
    component_paths: &[String],
    has_multiple_types: bool,
    has_hooks_yaml: bool,
) -> String {
    use crate::manifest::builder::{
        build_plugin_manifest, PluginComponentsOpts, PluginManifestOpts,
    };

    let type_str = if has_multiple_types {
        "composite"
    } else {
        artifacts.first().map_or("composite", |a| a.kind.to_type_string())
    };
    let description = artifacts
        .first()
        .and_then(|a| a.metadata.description.as_deref())
        .unwrap_or("Migrated from .claude/ configuration");

    // Group component paths by type
    let skill_paths: Vec<String> =
        component_paths.iter().filter(|p| p.starts_with("skills/")).cloned().collect();
    let agent_paths: Vec<String> =
        component_paths.iter().filter(|p| p.starts_with("agents/")).cloned().collect();
    let mcp_paths: Vec<String> =
        component_paths.iter().filter(|p| *p == ".mcp.json").cloned().collect();
    let hook_paths: Vec<String> =
        component_paths.iter().filter(|p| p.starts_with("hooks/")).cloned().collect();
    let style_paths: Vec<String> = component_paths
        .iter()
        .filter(|p| {
            !p.starts_with("skills/")
                && !p.starts_with("agents/")
                && *p != ".mcp.json"
                && !p.starts_with("hooks/")
                && *p != "lsp.json"
                && !p.starts_with("extensions/")
        })
        .cloned()
        .collect();

    let all_scripts: Vec<String> = artifacts
        .iter()
        .flat_map(|a| {
            let scripts_root = Path::new("scripts");
            a.referenced_scripts.iter().map(move |p| {
                let relative = p.strip_prefix(scripts_root).unwrap_or(p);
                format!("scripts/{}", relative.to_string_lossy())
            })
        })
        .collect();

    // Only append hooks from skill/command frontmatter when no Hook artifact already emitted hooks
    let final_hooks = if !hook_paths.is_empty() {
        Some(hook_paths)
    } else if has_hooks_yaml {
        Some(vec!["hooks/hooks.json".to_string()])
    } else {
        None
    };

    let skills_opt = if skill_paths.is_empty() { None } else { Some(skill_paths) };
    let agents_opt = if agent_paths.is_empty() { None } else { Some(agent_paths) };
    let mcp_opt = if mcp_paths.is_empty() { None } else { Some(mcp_paths) };
    let styles_opt = if style_paths.is_empty() { None } else { Some(style_paths) };
    let scripts_opt = if all_scripts.is_empty() { None } else { Some(all_scripts) };

    build_plugin_manifest(
        &PluginManifestOpts {
            name: plugin_name,
            version: "0.1.0",
            plugin_type: Some(type_str),
            description: Some(description),
            engines: None,
        },
        Some(&PluginComponentsOpts {
            skills: skills_opt.as_deref(),
            agents: agents_opt.as_deref(),
            mcp_servers: mcp_opt.as_deref(),
            hooks: final_hooks.as_deref(),
            output_styles: styles_opt.as_deref(),
            scripts: scripts_opt.as_deref(),
        }),
    )
}

/// Check if a file path refers to a `SKILL.md` file.
fn file_is_skill_md(path: &Path) -> bool {
    path.file_name().and_then(|f| f.to_str()).is_some_and(|f| f == "SKILL.md")
}

/// Rewrite `${CLAUDE_SKILL_DIR}/scripts/` paths in SKILL.md content.
fn rewrite_skill_dir_paths(content: &str) -> String {
    content.replace("${CLAUDE_SKILL_DIR}/scripts/", "${CLAUDE_SKILL_DIR}/../../scripts/")
}

/// Rewrite relative `command` paths in hook handlers to absolute paths.
///
/// Parses the hooks JSON, finds `"type": "command"` handlers, and resolves
/// relative `command` paths against the project root (derived from `source_path`).
fn rewrite_hook_command_paths(content: &str, source_path: &Path) -> String {
    let mut json: serde_json::Value = match serde_json::from_str(content) {
        Ok(v) => v,
        Err(_) => return content.to_string(),
    };

    // source_path is .claude/settings.json → project root is grandparent
    let project_root = source_path
        .parent() // .claude/
        .and_then(Path::parent); // project root

    if let Some(root) = project_root {
        rewrite_commands_recursive(&mut json, root);
    }

    serde_json::to_string_pretty(&json).unwrap_or_else(|_| content.to_string())
}

/// Recursively walk JSON and rewrite relative command paths to absolute.
fn rewrite_commands_recursive(value: &mut serde_json::Value, project_root: &Path) {
    match value {
        serde_json::Value::Object(map) => {
            let is_command_type =
                map.get("type").and_then(|v| v.as_str()).is_some_and(|t| t == "command");
            if is_command_type {
                if let Some(cmd_val) = map.get_mut("command") {
                    if let Some(cmd_str) = cmd_val.as_str() {
                        let rewritten = rewrite_single_command(cmd_str, project_root);
                        *cmd_val = serde_json::Value::String(rewritten);
                    }
                }
            }
            for v in map.values_mut() {
                rewrite_commands_recursive(v, project_root);
            }
        },
        serde_json::Value::Array(arr) => {
            for v in arr {
                rewrite_commands_recursive(v, project_root);
            }
        },
        _ => {},
    }
}

/// Rewrite a single command string's script path from relative to absolute.
fn rewrite_single_command(cmd: &str, project_root: &Path) -> String {
    let parts: Vec<&str> = cmd.splitn(2, char::is_whitespace).collect();
    let script = parts.first().copied().unwrap_or(cmd);

    // Only rewrite relative paths (starts with ./ or contains / but not absolute)
    let path = Path::new(script);
    if path.is_absolute() || (!script.starts_with("./") && !script.contains('/')) {
        return cmd.to_string();
    }

    let absolute = project_root.join(script);
    let abs_str = absolute.to_string_lossy();

    if parts.len() > 1 {
        format!("{abs_str} {}", parts.get(1).copied().unwrap_or(""))
    } else {
        abs_str.into_owned()
    }
}

/// Convert hooks YAML block to JSON format.
fn convert_hooks_yaml_to_json(hooks_yaml: &str) -> String {
    // Simple conversion: parse key-value pairs from YAML-like format
    let mut json_parts = Vec::new();
    let mut current_key: Option<String> = None;
    let mut current_value: Option<String> = None;

    for line in hooks_yaml.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // Check if this is a top-level key (no leading whitespace in original, or key: value)
        if !line.starts_with(' ') && !line.starts_with('\t') {
            // Save previous key-value if any
            if let (Some(k), Some(v)) = (current_key.take(), current_value.take()) {
                json_parts.push(format!("  \"{k}\": \"{v}\""));
            }
            if let Some(pos) = trimmed.find(':') {
                let key = trimmed[..pos].trim();
                let val = trimmed[pos + 1..].trim();
                current_key = Some(key.to_string());
                if val.is_empty() {
                    current_value = None;
                } else {
                    current_value = Some(val.to_string());
                }
            }
        } else {
            // Indented line: either start a new key (if none yet) or continue the current value.
            if current_key.is_none() {
                if let Some(pos) = trimmed.find(':') {
                    let key = trimmed[..pos].trim();
                    let val = trimmed[pos + 1..].trim();
                    current_key = Some(key.to_string());
                    if val.is_empty() {
                        current_value = None;
                    } else {
                        current_value = Some(val.to_string());
                    }
                }
            } else if current_value.is_none() {
                current_value = Some(trimmed.to_string());
            } else if let Some(ref mut v) = current_value {
                v.push(' ');
                v.push_str(trimmed);
            }
        }
    }

    // Save last key-value
    if let (Some(k), Some(v)) = (current_key, current_value) {
        json_parts.push(format!("  \"{k}\": \"{v}\""));
    }

    if json_parts.is_empty() {
        "{}".to_string()
    } else {
        format!("{{\n{}\n}}", json_parts.join(",\n"))
    }
}

/// Generate `aipm.toml` for a migrated plugin.
fn generate_plugin_manifest(artifact: &Artifact, plugin_name: &str) -> String {
    use crate::manifest::builder::{
        build_plugin_manifest, PluginComponentsOpts, PluginManifestOpts,
    };

    let type_str = artifact.kind.to_type_string();

    let description =
        artifact.metadata.description.as_deref().unwrap_or("Migrated from .claude/ configuration");

    let mut skills: Option<Vec<String>> = None;
    let mut agents: Option<Vec<String>> = None;
    let mut mcp_servers: Option<Vec<String>> = None;
    let mut hooks: Option<Vec<String>> = None;
    let mut output_styles: Option<Vec<String>> = None;

    match artifact.kind {
        ArtifactKind::Skill | ArtifactKind::Command => {
            skills = Some(vec![format!("skills/{}/SKILL.md", artifact.name)]);
        },
        ArtifactKind::Agent => {
            agents = Some(vec![format!("agents/{}.md", artifact.name)]);
        },
        ArtifactKind::McpServer => {
            mcp_servers = Some(vec![".mcp.json".to_string()]);
        },
        ArtifactKind::Hook => {
            hooks = Some(vec!["hooks/hooks.json".to_string()]);
        },
        ArtifactKind::OutputStyle => {
            output_styles = Some(vec![format!("{}.md", artifact.name)]);
        },
        ArtifactKind::LspServer | ArtifactKind::Extension => {
            // LSP and Extension manifests are handled via plugin.json fields
        },
    }

    // Scripts component (if any) — preserves relative path structure
    // Scripts component (if any) — preserves relative path structure
    let scripts = if artifact.referenced_scripts.is_empty() {
        None
    } else {
        let scripts_root = Path::new("scripts");
        let script_paths: Vec<String> = artifact
            .referenced_scripts
            .iter()
            .map(|p| {
                let relative = p.strip_prefix(scripts_root).unwrap_or(p);
                format!("scripts/{}", relative.to_string_lossy())
            })
            .collect();
        Some(script_paths)
    };

    // Hooks component (if extracted from skill/command frontmatter)
    if artifact.metadata.hooks.is_some() && artifact.kind != ArtifactKind::Hook {
        hooks = Some(vec!["hooks/hooks.json".to_string()]);
    }

    build_plugin_manifest(
        &PluginManifestOpts {
            name: plugin_name,
            version: "0.1.0",
            plugin_type: Some(type_str),
            description: Some(description),
            engines: None,
        },
        Some(&PluginComponentsOpts {
            skills: skills.as_deref(),
            agents: agents.as_deref(),
            mcp_servers: mcp_servers.as_deref(),
            hooks: hooks.as_deref(),
            output_styles: output_styles.as_deref(),
            scripts: scripts.as_deref(),
        }),
    )
}

/// Build `PluginJsonComponents` from a set of artifact kinds.
///
/// Maps each distinct kind to its canonical component path.
fn components_from_kinds(
    kinds: &[ArtifactKind],
) -> crate::generate::plugin_json::Components<'static> {
    let distinct: HashSet<&ArtifactKind> = kinds.iter().collect();
    crate::generate::plugin_json::Components {
        skills: if distinct.contains(&ArtifactKind::Skill)
            || distinct.contains(&ArtifactKind::Command)
        {
            Some("./skills/")
        } else {
            None
        },
        agents: if distinct.contains(&ArtifactKind::Agent) { Some("./agents/") } else { None },
        mcp_servers: if distinct.contains(&ArtifactKind::McpServer) {
            Some("./.mcp.json")
        } else {
            None
        },
        hooks: if distinct.contains(&ArtifactKind::Hook) {
            Some("./hooks/hooks.json")
        } else {
            None
        },
        output_styles: if distinct.contains(&ArtifactKind::OutputStyle) {
            Some("./")
        } else {
            None
        },
        lsp_servers: if distinct.contains(&ArtifactKind::LspServer) {
            Some("./lsp.json")
        } else {
            None
        },
        extensions: if distinct.contains(&ArtifactKind::Extension) {
            Some("./extensions/")
        } else {
            None
        },
    }
}

/// Generate `.claude-plugin/plugin.json` for a migrated plugin.
fn generate_plugin_json(name: &str, metadata: &ArtifactMetadata, kind: &ArtifactKind) -> String {
    generate_plugin_json_multi(name, metadata, std::slice::from_ref(kind))
}

/// Generate `plugin.json` with component fields for all provided artifact kinds.
fn generate_plugin_json_multi(
    name: &str,
    metadata: &ArtifactMetadata,
    kinds: &[ArtifactKind],
) -> String {
    let description =
        metadata.description.as_deref().unwrap_or("Migrated from .claude/ configuration");
    let components = components_from_kinds(kinds);
    crate::generate::plugin_json::generate(
        &crate::generate::plugin_json::Opts { name, version: "0.1.0", description },
        Some(&components),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;

    struct MockFs {
        exists: HashSet<PathBuf>,
        dirs: HashMap<PathBuf, Vec<crate::fs::DirEntry>>,
        files: HashMap<PathBuf, String>,
        written: Mutex<HashMap<PathBuf, Vec<u8>>>,
        /// When set, write_file returns PermissionDenied for this path.
        fail_write_path: Mutex<Option<PathBuf>>,
        /// When set, is_file returns true and read_to_string returns PermissionDenied.
        /// Simulates a readable-looking but unreadable file (e.g. permission error).
        fail_read_path: Mutex<Option<PathBuf>>,
    }

    impl MockFs {
        fn new() -> Self {
            Self {
                exists: HashSet::new(),
                dirs: HashMap::new(),
                files: HashMap::new(),
                written: Mutex::new(HashMap::new()),
                fail_write_path: Mutex::new(None),
                fail_read_path: Mutex::new(None),
            }
        }

        fn get_written(&self, path: &Path) -> Option<String> {
            self.written
                .lock()
                .expect("MockFs::get_written: mutex poisoned")
                .get(path)
                .and_then(|b| String::from_utf8(b.clone()).ok())
        }

        fn set_fail_write(&self, path: PathBuf) {
            *self.fail_write_path.lock().expect("MockFs::set_fail_write: mutex poisoned") =
                Some(path);
        }

        fn set_fail_read(&self, path: PathBuf) {
            *self.fail_read_path.lock().expect("MockFs::set_fail_read: mutex poisoned") =
                Some(path);
        }
    }

    impl crate::fs::Fs for MockFs {
        fn exists(&self, path: &Path) -> bool {
            self.exists.contains(path)
        }

        fn is_file(&self, path: &Path) -> bool {
            // A path is a "file" if it has content in the files map OR is set as fail_read_path
            // (simulating a regular file that exists but can't be read due to permissions).
            // This allows tests to put paths in `exists` without `files` to simulate
            // non-regular-file entries (symlinks to dirs, etc.) for is_file() guards.
            self.files.contains_key(path)
                || self
                    .fail_read_path
                    .lock()
                    .expect("MockFs::is_file: mutex poisoned")
                    .as_ref()
                    .is_some_and(|p| p == path)
        }

        fn create_dir_all(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }

        fn write_file(&self, path: &Path, content: &[u8]) -> std::io::Result<()> {
            let fail = self
                .fail_write_path
                .lock()
                .expect("MockFs::write_file: mutex poisoned")
                .as_ref()
                .is_some_and(|fp| fp == path);
            if fail {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!("write denied: {}", path.display()),
                ));
            }
            self.written
                .lock()
                .expect("MockFs::write_file: mutex poisoned")
                .insert(path.to_path_buf(), content.to_vec());
            Ok(())
        }

        fn read_to_string(&self, path: &Path) -> std::io::Result<String> {
            let is_fail_read = self
                .fail_read_path
                .lock()
                .expect("MockFs::read_to_string: mutex poisoned")
                .as_ref()
                .is_some_and(|p| p == path);
            if is_fail_read {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!("read denied: {}", path.display()),
                ));
            }
            self.files.get(path).cloned().ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("not found: {}", path.display()),
                )
            })
        }

        fn read_dir(&self, path: &Path) -> std::io::Result<Vec<crate::fs::DirEntry>> {
            self.dirs.get(path).cloned().ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("dir not found: {}", path.display()),
                )
            })
        }
    }

    fn make_skill_artifact() -> Artifact {
        Artifact {
            kind: ArtifactKind::Skill,
            name: "deploy".to_string(),
            source_path: PathBuf::from("/src/skills/deploy"),
            files: vec![PathBuf::from("SKILL.md")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("deploy".to_string()),
                description: Some("Deploy app".to_string()),
                ..ArtifactMetadata::default()
            },
        }
    }

    fn make_command_artifact() -> Artifact {
        Artifact {
            kind: ArtifactKind::Command,
            name: "review".to_string(),
            source_path: PathBuf::from("/src/commands/review.md"),
            files: vec![PathBuf::from("review.md")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                model_invocation_disabled: true,
                ..ArtifactMetadata::default()
            },
        }
    }

    #[test]
    fn emit_creates_plugin_directory_structure() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_skill_artifact();
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        // Check that aipm.toml was written
        assert!(fs.get_written(Path::new("/ai/deploy/aipm.toml")).is_some());
        // Check that plugin.json was written
        assert!(fs.get_written(Path::new("/ai/deploy/.claude-plugin/plugin.json")).is_some());
    }

    #[test]
    fn emit_generates_valid_aipm_toml() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_skill_artifact();
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let toml_content = fs.get_written(Path::new("/ai/deploy/aipm.toml"));
        assert!(toml_content.is_some());
        if let Some(content) = toml_content {
            assert!(content.contains("name = \"deploy\""));
            assert!(content.contains("type = \"skill\""));
            assert!(content.contains("version = \"0.1.0\""));
        }
    }

    #[test]
    fn emit_generates_plugin_json() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_skill_artifact();
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let json_content = fs.get_written(Path::new("/ai/deploy/.claude-plugin/plugin.json"));
        assert!(json_content.is_some());
        if let Some(content) = json_content {
            assert!(content.contains("\"name\": \"deploy\""));
            assert!(content.contains("\"version\": \"0.1.0\""));
        }
    }

    #[test]
    fn emit_copies_skill_files() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_skill_artifact();
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let skill_content = fs.get_written(Path::new("/ai/deploy/skills/deploy/SKILL.md"));
        assert!(skill_content.is_some_and(|c| c == "Deploy content"));
    }

    #[test]
    fn emit_skill_files_absolute_path_skips_parent_dir_creation() {
        // When artifact.files contains an absolute path (e.g. PathBuf::from("/")),
        // joining it to the skill dest produces a root path whose parent() is None.
        // This test covers the None arm of `if let Some(parent) = dest.parent()` in
        // emit_skill_files.  The file is not a regular file in MockFs so it is skipped
        // after the parent-dir check, and emit_plugin should still succeed.
        let fs = MockFs::new();
        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = Artifact {
            kind: ArtifactKind::Skill,
            name: "deploy".to_string(),
            source_path: PathBuf::from("/src/skills/deploy"),
            // Absolute path: plugin_dir.join("skills").join("deploy").join("/") == "/"
            // whose parent() is None.
            files: vec![PathBuf::from("/")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("deploy".to_string()),
                description: Some("Deploy app".to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok(), "emit_plugin should succeed even with an absolute file entry");
    }

    #[test]
    fn emit_copies_referenced_scripts() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/SKILL.md"),
            "Run ${CLAUDE_SKILL_DIR}/scripts/deploy.sh".to_string(),
        );
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/scripts/deploy.sh"),
            "#!/bin/bash\necho deploy".to_string(),
        );
        fs.exists.insert(PathBuf::from("/src/skills/deploy/scripts/deploy.sh"));

        let existing = HashSet::new();
        let mut counter = 0;
        let mut artifact = make_skill_artifact();
        artifact.referenced_scripts = vec![PathBuf::from("scripts/deploy.sh")];
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let script_content = fs.get_written(Path::new("/ai/deploy/scripts/deploy.sh"));
        assert!(script_content.is_some());
    }

    #[test]
    fn emit_rewrites_claude_skill_dir() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/SKILL.md"),
            "Run ${CLAUDE_SKILL_DIR}/scripts/deploy.sh here".to_string(),
        );

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_skill_artifact();
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let content = fs.get_written(Path::new("/ai/deploy/skills/deploy/SKILL.md"));
        assert!(content.as_ref().is_some_and(|c| c.contains("${CLAUDE_SKILL_DIR}/../../scripts/")));
        assert!(content.as_ref().is_some_and(|c| !c.contains("${CLAUDE_SKILL_DIR}/scripts/")));
    }

    #[test]
    fn emit_extracts_hooks_to_json() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());

        let existing = HashSet::new();
        let mut counter = 0;
        let mut artifact = make_skill_artifact();
        artifact.metadata.hooks = Some("PreToolUse: check_deploy".to_string());
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let hooks_content = fs.get_written(Path::new("/ai/deploy/hooks/hooks.json"));
        assert!(hooks_content.is_some());
        if let Some(content) = hooks_content {
            assert!(content.contains("PreToolUse"));
        }
    }

    #[test]
    fn emit_command_as_skill() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/commands/review.md"),
            "Review the code carefully".to_string(),
        );

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_command_artifact();
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let skill_content = fs.get_written(Path::new("/ai/review/skills/review/SKILL.md"));
        assert!(skill_content
            .as_ref()
            .is_some_and(|c| c.contains("disable-model-invocation: true")));
    }

    #[test]
    fn emit_command_wraps_with_frontmatter() {
        let mut fs = MockFs::new();
        fs.files
            .insert(PathBuf::from("/src/commands/review.md"), "Plain markdown content".to_string());

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_command_artifact();
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let skill_content = fs.get_written(Path::new("/ai/review/skills/review/SKILL.md"));
        assert!(skill_content.as_ref().is_some_and(|c| c.starts_with("---\n")));
        assert!(skill_content.as_ref().is_some_and(|c| c.contains("name: review")));
    }

    #[test]
    fn emit_command_with_existing_frontmatter_injects_disable_model_invocation() {
        // Covers the `content.trim_start().starts_with("---")` True branch in
        // `emit_command_as_skill` (line 178): when the command source file already
        // has YAML frontmatter, the function must inject `disable-model-invocation: true`
        // into the existing block rather than wrapping the content in new frontmatter.
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/commands/review.md"),
            "---\nname: review\ndescription: Code review helper\n---\nReview the code carefully"
                .to_string(),
        );

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_command_artifact();
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let skill_content = fs.get_written(Path::new("/ai/review/skills/review/SKILL.md"));
        assert!(
            skill_content.as_ref().is_some_and(|c| c.contains("disable-model-invocation: true")),
            "expected disable-model-invocation injected into existing frontmatter"
        );
        // The original frontmatter fields must be preserved
        assert!(
            skill_content.as_ref().is_some_and(|c| c.contains("name: review")),
            "original frontmatter name field must be preserved"
        );
        // The body content must remain
        assert!(
            skill_content.as_ref().is_some_and(|c| c.contains("Review the code carefully")),
            "command body must be preserved after frontmatter injection"
        );
    }

    #[test]
    fn resolve_name_no_conflict() {
        let existing = HashSet::new();
        let mut counter = 0;
        let mut actions = Vec::new();
        let name = resolve_plugin_name("deploy", &existing, &mut counter, &mut actions);
        assert_eq!(name, "deploy");
        assert!(actions.is_empty());
    }

    #[test]
    fn resolve_name_conflict_renames() {
        let mut existing = HashSet::new();
        existing.insert("deploy".to_string());
        let mut counter = 0;
        let mut actions = Vec::new();
        let name = resolve_plugin_name("deploy", &existing, &mut counter, &mut actions);
        assert_eq!(name, "deploy-renamed-1");
        assert_eq!(actions.len(), 1);
        assert!(matches!(&actions[0], Action::Renamed { .. }));
    }

    #[test]
    fn resolve_name_multiple_conflicts() {
        let mut existing = HashSet::new();
        existing.insert("deploy".to_string());
        existing.insert("lint".to_string());
        let mut counter = 0;
        let mut actions = Vec::new();

        let name1 = resolve_plugin_name("deploy", &existing, &mut counter, &mut actions);
        let name2 = resolve_plugin_name("lint", &existing, &mut counter, &mut actions);

        assert_eq!(name1, "deploy-renamed-1");
        assert_eq!(name2, "lint-renamed-2");
        assert_eq!(actions.len(), 2);
    }

    #[test]
    fn convert_hooks_yaml_basic() {
        let result = convert_hooks_yaml_to_json("PreToolUse: check_deploy");
        assert!(result.contains("PreToolUse"));
        assert!(result.contains("check_deploy"));
    }

    #[test]
    fn convert_hooks_yaml_empty() {
        let result = convert_hooks_yaml_to_json("");
        assert_eq!(result, "{}");
    }

    #[test]
    fn convert_hooks_yaml_multiline() {
        let result =
            convert_hooks_yaml_to_json("PreToolUse:\n  check_deploy\nPostToolUse:\n  log_result");
        assert!(result.contains("PreToolUse"));
        assert!(result.contains("PostToolUse"));
    }

    #[test]
    fn convert_hooks_yaml_with_blank_lines() {
        let result = convert_hooks_yaml_to_json("PreToolUse: check\n\nPostToolUse: log");
        assert!(result.contains("PreToolUse"));
        assert!(result.contains("PostToolUse"));
    }

    #[test]
    fn inject_disable_no_frontmatter() {
        let result = inject_disable_model_invocation("just plain text");
        assert_eq!(result, "just plain text");
    }

    #[test]
    fn inject_disable_with_frontmatter() {
        let result = inject_disable_model_invocation("---\nname: test\n---\nbody");
        assert!(result.contains("disable-model-invocation: true"));
        assert!(result.contains("name: test"));
    }

    #[test]
    fn inject_disable_no_closing_delimiter() {
        let result = inject_disable_model_invocation("---\nname: test\nno closing");
        assert_eq!(result, "---\nname: test\nno closing");
    }

    #[test]
    fn rewrite_paths_no_scripts() {
        let result = rewrite_skill_dir_paths("no script references here");
        assert_eq!(result, "no script references here");
    }

    #[test]
    fn rewrite_paths_with_scripts() {
        let result = rewrite_skill_dir_paths("run ${CLAUDE_SKILL_DIR}/scripts/deploy.sh");
        assert!(result.contains("${CLAUDE_SKILL_DIR}/../../scripts/deploy.sh"));
    }

    #[test]
    fn file_is_skill_md_true() {
        assert!(file_is_skill_md(Path::new("SKILL.md")));
        assert!(file_is_skill_md(Path::new("dir/SKILL.md")));
    }

    #[test]
    fn file_is_skill_md_false() {
        assert!(!file_is_skill_md(Path::new("readme.md")));
        assert!(!file_is_skill_md(Path::new("skill.md")));
    }

    #[test]
    fn generate_manifest_with_scripts_and_hooks() {
        let artifact = Artifact {
            kind: ArtifactKind::Skill,
            name: "deploy".to_string(),
            source_path: PathBuf::from("/src"),
            files: vec![PathBuf::from("SKILL.md")],
            referenced_scripts: vec![PathBuf::from("scripts/deploy.sh")],
            metadata: ArtifactMetadata {
                name: Some("deploy".to_string()),
                description: Some("Deploy app".to_string()),
                hooks: Some("PreToolUse: check".to_string()),
                ..ArtifactMetadata::default()
            },
        };
        let manifest = generate_plugin_manifest(&artifact, "deploy");
        assert!(manifest.contains("scripts = [\"scripts/deploy.sh\"]"));
        assert!(manifest.contains("hooks = [\"hooks/hooks.json\"]"));
    }

    #[test]
    fn generate_manifest_no_description() {
        let artifact = Artifact {
            kind: ArtifactKind::Command,
            name: "review".to_string(),
            source_path: PathBuf::from("/src"),
            files: vec![],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata::default(),
        };
        let manifest = generate_plugin_manifest(&artifact, "review");
        assert!(manifest.contains("Migrated from .claude/ configuration"));
    }

    #[test]
    fn generate_plugin_json_with_description() {
        let metadata = ArtifactMetadata {
            description: Some("Test desc".to_string()),
            ..ArtifactMetadata::default()
        };
        let json = generate_plugin_json("test", &metadata, &ArtifactKind::Skill);
        assert!(json.contains("Test desc"));
    }

    #[test]
    fn generate_plugin_json_no_description() {
        let json = generate_plugin_json("test", &ArtifactMetadata::default(), &ArtifactKind::Skill);
        assert!(json.contains("Migrated from .claude/ configuration"));
    }

    #[test]
    fn emit_command_with_existing_frontmatter() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/commands/review.md"),
            "---\nname: review\ndescription: Code review\n---\nReview body".to_string(),
        );

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_command_artifact();
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let skill_content = fs.get_written(Path::new("/ai/review/skills/review/SKILL.md"));
        assert!(skill_content
            .as_ref()
            .is_some_and(|c| c.contains("disable-model-invocation: true")));
        assert!(skill_content.as_ref().is_some_and(|c| c.contains("name: review")));
    }

    #[test]
    fn convert_hooks_yaml_indented_continuation() {
        let result = convert_hooks_yaml_to_json("PreToolUse:\n  first_value\n  second_value");
        assert!(result.contains("PreToolUse"));
        assert!(result.contains("first_value second_value"));
    }

    #[test]
    fn convert_hooks_yaml_no_colon() {
        let result = convert_hooks_yaml_to_json("no-colon-here");
        assert_eq!(result, "{}");
    }

    #[test]
    fn convert_hooks_yaml_key_with_empty_value_then_non_indented() {
        let result = convert_hooks_yaml_to_json("Key1:\nKey2: value2");
        assert!(result.contains("Key2"));
    }

    #[test]
    fn convert_hooks_yaml_tab_indented() {
        let result = convert_hooks_yaml_to_json("PreToolUse:\n\ttab_value");
        assert!(result.contains("PreToolUse"));
    }

    #[test]
    fn emit_skill_with_missing_script() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());
        // Script referenced but does NOT exist on disk
        let existing = HashSet::new();
        let mut counter = 0;
        let mut artifact = make_skill_artifact();
        artifact.referenced_scripts = vec![PathBuf::from("scripts/missing.sh")];
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        // Script should not be written
        assert!(fs.get_written(Path::new("/ai/deploy/scripts/missing.sh")).is_none());
    }

    #[test]
    fn emit_command_copies_referenced_scripts_from_parent_dir() {
        // Command artifact: source_path has an extension (".md"), so copy_referenced_scripts
        // resolves the script relative to the parent directory of the source file.
        // Covers the `artifact.source_path.extension().is_some()` branch.
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/commands/review.md"), "Review the code".to_string());
        fs.files.insert(
            PathBuf::from("/src/commands/scripts/run.sh"),
            "#!/bin/bash\necho run".to_string(),
        );
        fs.exists.insert(PathBuf::from("/src/commands/scripts/run.sh"));

        let existing = HashSet::new();
        let mut counter = 0;
        let mut artifact = make_command_artifact();
        artifact.referenced_scripts = vec![PathBuf::from("scripts/run.sh")];
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        let script_content = fs.get_written(Path::new("/ai/review/scripts/run.sh"));
        assert!(script_content.is_some(), "script should be copied to plugin scripts/ dir");
        assert!(
            script_content.as_deref().unwrap_or("").contains("echo run"),
            "script content should be preserved"
        );
    }

    #[test]
    fn convert_hooks_indented_line_without_key() {
        // Indented line before any key is set — should be ignored
        let result = convert_hooks_yaml_to_json("  indented_no_key\nKey: value");
        assert!(result.contains("Key"));
    }

    #[test]
    fn convert_hooks_indented_key_value_before_top_level_key() {
        // Indented "key: value" line when current_key is None covers the
        // inner `if let Some(pos)` branch with a non-empty value.
        let result = convert_hooks_yaml_to_json("  nested: indented-value\nTopKey: topval");
        assert!(result.contains("\"nested\": \"indented-value\""));
        assert!(result.contains("\"TopKey\": \"topval\""));
    }

    #[test]
    fn convert_hooks_indented_key_empty_value_before_top_level_key() {
        // Indented "key:" (empty value) when current_key is None — exercises the
        // val.is_empty() true branch in the indented-no-current-key path.
        let result = convert_hooks_yaml_to_json("  nested:\nTopKey: topval");
        // "nested" had no value so it is not emitted
        assert!(!result.contains("\"nested\""));
        assert!(result.contains("\"TopKey\": \"topval\""));
    }

    #[test]
    fn emit_rejects_unsafe_name_with_traversal() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/../etc/SKILL.md"), "bad".to_string());

        let existing = HashSet::new();
        let mut counter = 0;
        let mut artifact = make_skill_artifact();
        artifact.name = "../etc".to_string();
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        if let Some((_, actions)) = result.ok() {
            assert!(actions.iter().any(|a| matches!(a, Action::Skipped { .. })));
        }
    }

    #[test]
    fn emit_rejects_unsafe_name_with_separator() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/a/b/SKILL.md"), "bad".to_string());

        let existing = HashSet::new();
        let mut counter = 0;
        let mut artifact = make_skill_artifact();
        artifact.name = "a/b".to_string();
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        if let Some((_, actions)) = result.ok() {
            assert!(actions.iter().any(|a| matches!(a, Action::Skipped { .. })));
        }
    }

    #[test]
    fn inject_disable_deduplicates_existing_key() {
        let content = "---\nname: test\ndisable-model-invocation: false\n---\nbody";
        let result = inject_disable_model_invocation(content);
        assert!(result.contains("disable-model-invocation: true"));
        // Should only appear once
        assert_eq!(result.matches("disable-model-invocation").count(), 1);
    }

    #[test]
    fn is_safe_path_segment_rejects_empty() {
        assert!(!is_safe_path_segment(""));
    }

    #[test]
    fn is_safe_path_segment_rejects_dot() {
        assert!(!is_safe_path_segment("."));
    }

    #[test]
    fn is_safe_path_segment_rejects_dotdot() {
        assert!(!is_safe_path_segment(".."));
    }

    #[test]
    fn is_safe_path_segment_rejects_backslash() {
        assert!(!is_safe_path_segment("a\\b"));
    }

    #[test]
    fn is_safe_path_segment_accepts_valid() {
        assert!(is_safe_path_segment("deploy"));
        assert!(is_safe_path_segment("my-plugin-123"));
    }

    #[test]
    fn emit_skill_skips_referenced_scripts_from_file_copy() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/scripts/deploy.sh"),
            "#!/bin/bash".to_string(),
        );
        fs.exists.insert(PathBuf::from("/src/skills/deploy/scripts/deploy.sh"));

        let existing = HashSet::new();
        let mut counter = 0;
        let mut artifact = make_skill_artifact();
        artifact.files = vec![PathBuf::from("SKILL.md"), PathBuf::from("scripts/deploy.sh")];
        artifact.referenced_scripts = vec![PathBuf::from("scripts/deploy.sh")];
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        // SKILL.md should be copied to skill dir
        assert!(fs.get_written(Path::new("/ai/deploy/skills/deploy/SKILL.md")).is_some());
        // scripts/deploy.sh should NOT be in skill dir (it's a referenced script)
        assert!(fs.get_written(Path::new("/ai/deploy/skills/deploy/scripts/deploy.sh")).is_none());
        // scripts/deploy.sh SHOULD be in the root scripts dir
        assert!(fs.get_written(Path::new("/ai/deploy/scripts/deploy.sh")).is_some());
    }

    #[test]
    fn emit_skill_keeps_unreferenced_scripts_in_skill_dir() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/scripts/helper.sh"),
            "#!/bin/bash".to_string(),
        );

        let existing = HashSet::new();
        let mut counter = 0;
        let mut artifact = make_skill_artifact();
        artifact.files = vec![PathBuf::from("SKILL.md"), PathBuf::from("scripts/helper.sh")];
        // helper.sh is NOT in referenced_scripts
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        // Unreferenced scripts stay in the skill dir
        assert!(fs.get_written(Path::new("/ai/deploy/skills/deploy/scripts/helper.sh")).is_some());
    }

    #[test]
    fn emit_preserves_nested_script_paths() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/scripts/tools/deploy.sh"),
            "#!/bin/bash".to_string(),
        );
        fs.exists.insert(PathBuf::from("/src/skills/deploy/scripts/tools/deploy.sh"));

        let existing = HashSet::new();
        let mut counter = 0;
        let mut artifact = make_skill_artifact();
        artifact.referenced_scripts = vec![PathBuf::from("scripts/tools/deploy.sh")];
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        // Nested path should be preserved under scripts/
        assert!(fs.get_written(Path::new("/ai/deploy/scripts/tools/deploy.sh")).is_some());
    }

    #[test]
    fn emit_skill_with_non_skill_md_files() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/SKILL.md"),
            "Deploy content with ${CLAUDE_SKILL_DIR}/scripts/run.sh".to_string(),
        );
        fs.files.insert(PathBuf::from("/src/skills/deploy/README.md"), "readme".to_string());

        let existing = HashSet::new();
        let mut counter = 0;
        let mut artifact = make_skill_artifact();
        artifact.files = vec![PathBuf::from("SKILL.md"), PathBuf::from("README.md")];
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        // SKILL.md should have rewritten paths
        let skill = fs.get_written(Path::new("/ai/deploy/skills/deploy/SKILL.md"));
        assert!(skill.as_ref().is_some_and(|c| c.contains("${CLAUDE_SKILL_DIR}/../../scripts/")));
        // README.md should be copied as-is
        let readme = fs.get_written(Path::new("/ai/deploy/skills/deploy/README.md"));
        assert!(readme.is_some_and(|c| c == "readme"));
    }

    #[test]
    fn emit_plugin_with_name_creates_structure() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());

        let artifact = make_skill_artifact();
        let result = emit_plugin_with_name(
            &artifact,
            "my-plugin",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        // Check that files were written at the specified plugin name
        assert!(fs.get_written(Path::new("/ai/my-plugin/aipm.toml")).is_some());
        assert!(fs.get_written(Path::new("/ai/my-plugin/.claude-plugin/plugin.json")).is_some());
        assert!(fs.get_written(Path::new("/ai/my-plugin/skills/deploy/SKILL.md")).is_some());
    }

    #[test]
    fn emit_plugin_with_name_command_artifact() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/commands/review.md"), "Review code".to_string());

        let artifact = make_command_artifact();
        let result = emit_plugin_with_name(
            &artifact,
            "review-plugin",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        let skill = fs.get_written(Path::new("/ai/review-plugin/skills/review/SKILL.md"));
        assert!(skill.as_ref().is_some_and(|c| c.contains("disable-model-invocation: true")));
    }

    #[test]
    fn emit_plugin_with_name_with_scripts() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy".to_string());
        fs.files
            .insert(PathBuf::from("/src/skills/deploy/scripts/run.sh"), "#!/bin/bash".to_string());
        fs.exists.insert(PathBuf::from("/src/skills/deploy/scripts/run.sh"));

        let mut artifact = make_skill_artifact();
        artifact.referenced_scripts = vec![PathBuf::from("scripts/run.sh")];
        let result = emit_plugin_with_name(
            &artifact,
            "deploy",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        assert!(fs.get_written(Path::new("/ai/deploy/scripts/run.sh")).is_some());
    }

    #[test]
    fn emit_plugin_with_name_with_hooks() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy".to_string());

        let mut artifact = make_skill_artifact();
        artifact.metadata.hooks = Some("PreToolUse: check".to_string());
        let result = emit_plugin_with_name(
            &artifact,
            "deploy",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        assert!(fs.get_written(Path::new("/ai/deploy/hooks/hooks.json")).is_some());
    }

    #[test]
    fn emit_package_plugin_single_skill() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());

        let artifact = make_skill_artifact();
        let result =
            emit_package_plugin("auth", &[artifact], Path::new("/ai"), true, ".claude-plugin", &fs);
        assert!(result.is_ok());

        // Check plugin structure
        assert!(fs.get_written(Path::new("/ai/auth/aipm.toml")).is_some());
        assert!(fs.get_written(Path::new("/ai/auth/.claude-plugin/plugin.json")).is_some());
        assert!(fs.get_written(Path::new("/ai/auth/skills/deploy/SKILL.md")).is_some());

        // Check aipm.toml content
        let toml = fs.get_written(Path::new("/ai/auth/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("name = \"auth\"")));
        assert!(toml.as_ref().is_some_and(|c| c.contains("type = \"skill\"")));
    }

    #[test]
    fn emit_package_plugin_multiple_artifacts_composite() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());
        fs.files.insert(PathBuf::from("/src/commands/review.md"), "Review code".to_string());

        let skill = make_skill_artifact();
        let cmd = make_command_artifact();
        let result = emit_package_plugin(
            "auth",
            &[skill, cmd],
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        // Both artifacts should be present
        assert!(fs.get_written(Path::new("/ai/auth/skills/deploy/SKILL.md")).is_some());
        assert!(fs.get_written(Path::new("/ai/auth/skills/review/SKILL.md")).is_some());

        // Should be composite type since it has both skills and commands
        let toml = fs.get_written(Path::new("/ai/auth/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("type = \"composite\"")));
    }

    #[test]
    fn emit_package_plugin_merges_hooks() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());

        let mut artifact = make_skill_artifact();
        artifact.metadata.hooks = Some("PreToolUse: check_deploy".to_string());

        let result =
            emit_package_plugin("auth", &[artifact], Path::new("/ai"), true, ".claude-plugin", &fs);
        assert!(result.is_ok());

        let hooks = fs.get_written(Path::new("/ai/auth/hooks/hooks.json"));
        assert!(hooks.is_some());
        assert!(hooks.as_ref().is_some_and(|c| c.contains("PreToolUse")));

        let toml = fs.get_written(Path::new("/ai/auth/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("hooks")));
    }

    #[test]
    fn emit_package_plugin_hook_artifact_suppresses_inline_hooks_entry() {
        // Covers the `has_hooks_yaml && hook_paths.is_empty()` False branch in
        // `generate_package_manifest`: when a Hook artifact is present (hook_paths is
        // non-empty), the inline hooks from a skill's frontmatter must NOT add a second
        // hooks entry to the manifest.
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());

        let mut skill = make_skill_artifact();
        skill.metadata.hooks = Some("PreToolUse: check_deploy".to_string());
        let hook = make_hook_artifact();

        let result = emit_package_plugin(
            "auth",
            &[skill, hook],
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        let toml = fs.get_written(Path::new("/ai/auth/aipm.toml"));
        // Manifest must reference hooks exactly once (from the Hook artifact)
        let hooks_entry_count = toml.as_ref().map_or(0, |c| c.matches("hooks/hooks.json").count());
        assert_eq!(hooks_entry_count, 1, "hooks entry should not be duplicated");
    }

    #[test]
    fn emit_package_plugin_with_scripts() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy".to_string());
        fs.files
            .insert(PathBuf::from("/src/skills/deploy/scripts/run.sh"), "#!/bin/bash".to_string());
        fs.exists.insert(PathBuf::from("/src/skills/deploy/scripts/run.sh"));

        let mut artifact = make_skill_artifact();
        artifact.referenced_scripts = vec![PathBuf::from("scripts/run.sh")];

        let result =
            emit_package_plugin("auth", &[artifact], Path::new("/ai"), true, ".claude-plugin", &fs);
        assert!(result.is_ok());

        assert!(fs.get_written(Path::new("/ai/auth/scripts/run.sh")).is_some());
        let toml = fs.get_written(Path::new("/ai/auth/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("scripts")));
    }

    #[test]
    fn emit_plugin_with_name_missing_script_skipped() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy".to_string());
        // Script referenced but does NOT exist on disk

        let mut artifact = make_skill_artifact();
        artifact.referenced_scripts = vec![PathBuf::from("scripts/missing.sh")];
        let result = emit_plugin_with_name(
            &artifact,
            "deploy",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        assert!(fs.get_written(Path::new("/ai/deploy/scripts/missing.sh")).is_none());
    }

    #[test]
    fn emit_package_plugin_command_only() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/commands/review.md"), "Review code".to_string());

        let cmd = make_command_artifact();
        let result =
            emit_package_plugin("auth", &[cmd], Path::new("/ai"), true, ".claude-plugin", &fs);
        assert!(result.is_ok());

        // Should be skill type (command converts to skill)
        let toml = fs.get_written(Path::new("/ai/auth/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("type = \"skill\"")));
        assert!(toml.as_ref().is_some_and(|c| !c.contains("composite")));
    }

    #[test]
    fn emit_package_plugin_missing_script() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy".to_string());

        let mut artifact = make_skill_artifact();
        artifact.referenced_scripts = vec![PathBuf::from("scripts/missing.sh")];

        let result =
            emit_package_plugin("auth", &[artifact], Path::new("/ai"), true, ".claude-plugin", &fs);
        assert!(result.is_ok());
        // Missing script should not be written
        assert!(fs.get_written(Path::new("/ai/auth/scripts/missing.sh")).is_none());
    }

    #[test]
    fn emit_package_plugin_empty_artifacts() {
        let fs = MockFs::new();
        let result =
            emit_package_plugin("empty", &[], Path::new("/ai"), true, ".claude-plugin", &fs);
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert!(actions.is_empty());
    }

    #[test]
    fn emit_plugin_no_manifest_skips_aipm_toml() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());
        let artifact = make_skill_artifact();
        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            false,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        // aipm.toml should NOT be written
        assert!(fs.get_written(Path::new("/ai/deploy/aipm.toml")).is_none());
        // plugin.json should still be written
        assert!(fs.get_written(Path::new("/ai/deploy/.claude-plugin/plugin.json")).is_some());
    }

    #[test]
    fn emit_plugin_with_name_no_manifest_skips_aipm_toml() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());
        let artifact = make_skill_artifact();
        let result = emit_plugin_with_name(
            &artifact,
            "deploy",
            Path::new("/ai"),
            false,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        assert!(fs.get_written(Path::new("/ai/deploy/aipm.toml")).is_none());
        assert!(fs.get_written(Path::new("/ai/deploy/.claude-plugin/plugin.json")).is_some());
    }

    #[test]
    fn emit_package_plugin_no_manifest_skips_aipm_toml() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());
        let artifact = make_skill_artifact();
        let result = emit_package_plugin(
            "auth",
            &[artifact],
            Path::new("/ai"),
            false,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        assert!(fs.get_written(Path::new("/ai/auth/aipm.toml")).is_none());
        assert!(fs.get_written(Path::new("/ai/auth/.claude-plugin/plugin.json")).is_some());
    }

    // =====================================================================
    // Tests for new artifact types: Agent, McpServer, Hook, OutputStyle
    // =====================================================================

    fn make_agent_artifact() -> Artifact {
        Artifact {
            kind: ArtifactKind::Agent,
            name: "reviewer".to_string(),
            source_path: PathBuf::from("/src/agents/reviewer.md"),
            files: vec![PathBuf::from("reviewer.md")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("reviewer".to_string()),
                description: Some("Reviews code".to_string()),
                ..ArtifactMetadata::default()
            },
        }
    }

    fn make_mcp_artifact() -> Artifact {
        Artifact {
            kind: ArtifactKind::McpServer,
            name: "project-mcp-servers".to_string(),
            source_path: PathBuf::from("/project/.mcp.json"),
            files: vec![PathBuf::from(".mcp.json")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("project-mcp-servers".to_string()),
                description: Some("2 MCP server(s) from .mcp.json".to_string()),
                raw_content: Some(r#"{"mcpServers":{"s1":{},"s2":{}}}"#.to_string()),
                ..ArtifactMetadata::default()
            },
        }
    }

    fn make_hook_artifact() -> Artifact {
        Artifact {
            kind: ArtifactKind::Hook,
            name: "project-hooks".to_string(),
            source_path: PathBuf::from("/project/.claude/settings.json"),
            files: Vec::new(),
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("project-hooks".to_string()),
                description: Some("Hooks from settings.json".to_string()),
                raw_content: Some(
                    r#"{"hooks":{"PreToolUse":[{"type":"command","command":"echo check"}]}}"#
                        .to_string(),
                ),
                ..ArtifactMetadata::default()
            },
        }
    }

    fn make_output_style_artifact() -> Artifact {
        Artifact {
            kind: ArtifactKind::OutputStyle,
            name: "concise".to_string(),
            source_path: PathBuf::from("/src/output-styles/concise.md"),
            files: vec![PathBuf::from("concise.md")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("concise".to_string()),
                description: Some("Short outputs".to_string()),
                ..ArtifactMetadata::default()
            },
        }
    }

    #[test]
    fn emit_agent_creates_agents_dir() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/agents/reviewer.md"),
            "You are a code reviewer.".to_string(),
        );

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_agent_artifact();
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        assert!(fs.get_written(Path::new("/ai/reviewer/agents/reviewer.md")).is_some());
        let toml = fs.get_written(Path::new("/ai/reviewer/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("type = \"agent\"")));
        assert!(toml.as_ref().is_some_and(|c| c.contains("agents = [\"agents/reviewer.md\"]")));
    }

    #[test]
    fn emit_agent_plugin_json_has_agents_field() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/agents/reviewer.md"),
            "You are a code reviewer.".to_string(),
        );

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_agent_artifact();
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let json = fs.get_written(Path::new("/ai/reviewer/.claude-plugin/plugin.json"));
        assert!(json.as_ref().is_some_and(|c| c.contains("\"agents\"")));
    }

    #[test]
    fn emit_mcp_writes_mcp_json() {
        let fs = MockFs::new();

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_mcp_artifact();
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        let mcp_content = fs.get_written(Path::new("/ai/project-mcp-servers/.mcp.json"));
        assert!(mcp_content.as_ref().is_some_and(|c| c.contains("mcpServers")));

        let toml = fs.get_written(Path::new("/ai/project-mcp-servers/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("type = \"mcp\"")));
        assert!(toml.as_ref().is_some_and(|c| c.contains("mcp_servers = [\".mcp.json\"]")));
    }

    #[test]
    fn emit_mcp_plugin_json_has_mcp_servers_field() {
        let fs = MockFs::new();

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_mcp_artifact();
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let json = fs.get_written(Path::new("/ai/project-mcp-servers/.claude-plugin/plugin.json"));
        assert!(json.as_ref().is_some_and(|c| c.contains("\"mcpServers\"")));
    }

    #[test]
    fn emit_hooks_writes_hooks_json() {
        let fs = MockFs::new();

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_hook_artifact();
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        let hooks_content = fs.get_written(Path::new("/ai/project-hooks/hooks/hooks.json"));
        assert!(hooks_content.as_ref().is_some_and(|c| c.contains("hooks")));

        let toml = fs.get_written(Path::new("/ai/project-hooks/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("type = \"hook\"")));
        assert!(toml.as_ref().is_some_and(|c| c.contains("hooks = [\"hooks/hooks.json\"]")));
    }

    #[test]
    fn emit_hooks_plugin_json_has_hooks_field() {
        let fs = MockFs::new();

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_hook_artifact();
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let json = fs.get_written(Path::new("/ai/project-hooks/.claude-plugin/plugin.json"));
        assert!(json.as_ref().is_some_and(|c| c.contains("\"hooks\"")));
    }

    #[test]
    fn emit_output_style_copies_to_plugin_root() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/output-styles/concise.md"), "Be concise.".to_string());

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_output_style_artifact();
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        let style_content = fs.get_written(Path::new("/ai/concise/concise.md"));
        assert!(style_content.is_some_and(|c| c == "Be concise."));

        let toml = fs.get_written(Path::new("/ai/concise/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("type = \"composite\"")));
        assert!(toml.as_ref().is_some_and(|c| c.contains("output_styles = [\"concise.md\"]")));
    }

    #[test]
    fn emit_output_style_plugin_json_has_output_styles_field() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/output-styles/concise.md"), "Be concise.".to_string());

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_output_style_artifact();
        let _result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );

        let json = fs.get_written(Path::new("/ai/concise/.claude-plugin/plugin.json"));
        assert!(json.as_ref().is_some_and(|c| c.contains("\"outputStyles\"")));
    }

    #[test]
    fn emit_plugin_with_name_agent() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/agents/reviewer.md"), "Agent content.".to_string());

        let artifact = make_agent_artifact();
        let result = emit_plugin_with_name(
            &artifact,
            "reviewer",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        assert!(fs.get_written(Path::new("/ai/reviewer/agents/reviewer.md")).is_some());
    }

    #[test]
    fn emit_plugin_with_name_mcp() {
        let fs = MockFs::new();
        let artifact = make_mcp_artifact();
        let result = emit_plugin_with_name(
            &artifact,
            "project-mcp-servers",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        assert!(fs.get_written(Path::new("/ai/project-mcp-servers/.mcp.json")).is_some());
    }

    #[test]
    fn emit_plugin_with_name_hook() {
        let fs = MockFs::new();
        let artifact = make_hook_artifact();
        let result = emit_plugin_with_name(
            &artifact,
            "project-hooks",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        assert!(fs.get_written(Path::new("/ai/project-hooks/hooks/hooks.json")).is_some());
    }

    #[test]
    fn emit_hook_artifact_with_metadata_hooks_skips_extra_hooks_json() {
        // Covers the False branch of `if artifact.kind != ArtifactKind::Hook` (line 310):
        // when a Hook artifact also carries `metadata.hooks` (YAML frontmatter), the
        // emitter must NOT write an extra hooks.json — the hooks are already handled
        // by emit_hooks_config via raw_content.
        let fs = MockFs::new();
        let mut artifact = make_hook_artifact();
        artifact.metadata.hooks = Some("PreToolUse: echo check".to_string());
        let result = emit_plugin_with_name(
            &artifact,
            "project-hooks",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        // hooks.json written once by emit_hooks_config (from raw_content)
        assert!(fs.get_written(Path::new("/ai/project-hooks/hooks/hooks.json")).is_some());
    }

    #[test]
    fn emit_plugin_with_name_output_style() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/output-styles/concise.md"), "Be concise.".to_string());

        let artifact = make_output_style_artifact();
        let result = emit_plugin_with_name(
            &artifact,
            "concise",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        assert!(fs.get_written(Path::new("/ai/concise/concise.md")).is_some());
    }

    #[test]
    fn emit_package_plugin_mixed_agent_and_skill() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy content".to_string());
        fs.files.insert(PathBuf::from("/src/agents/reviewer.md"), "Agent content.".to_string());

        let skill = make_skill_artifact();
        let agent = make_agent_artifact();
        let result = emit_package_plugin(
            "auth",
            &[skill, agent],
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        assert!(fs.get_written(Path::new("/ai/auth/skills/deploy/SKILL.md")).is_some());
        assert!(fs.get_written(Path::new("/ai/auth/agents/reviewer.md")).is_some());

        let toml = fs.get_written(Path::new("/ai/auth/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("type = \"composite\"")));
        assert!(toml.as_ref().is_some_and(|c| c.contains("skills =")));
        assert!(toml.as_ref().is_some_and(|c| c.contains("agents =")));
    }

    #[test]
    fn emit_package_plugin_hook_and_mcp() {
        let fs = MockFs::new();

        let hook = make_hook_artifact();
        let mcp = make_mcp_artifact();
        let result = emit_package_plugin(
            "infra",
            &[hook, mcp],
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        assert!(fs.get_written(Path::new("/ai/infra/hooks/hooks.json")).is_some());
        assert!(fs.get_written(Path::new("/ai/infra/.mcp.json")).is_some());

        let toml = fs.get_written(Path::new("/ai/infra/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("type = \"composite\"")));
        assert!(toml.as_ref().is_some_and(|c| c.contains("hooks =")));
        assert!(toml.as_ref().is_some_and(|c| c.contains("mcp_servers =")));
    }

    #[test]
    fn emit_hook_with_script_references() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/project/.claude/scripts/validate.sh"),
            "#!/bin/bash\nexit 0".to_string(),
        );
        fs.exists.insert(PathBuf::from("/project/.claude/scripts/validate.sh"));

        let mut artifact = make_hook_artifact();
        artifact.referenced_scripts = vec![PathBuf::from("./scripts/validate.sh")];

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        // Hook scripts use source_path.parent() for resolution
        assert!(fs.get_written(Path::new("/ai/project-hooks/hooks/hooks.json")).is_some());
    }

    #[test]
    fn emit_mcp_no_raw_content_falls_back_to_source() {
        let mut fs = MockFs::new();
        fs.files
            .insert(PathBuf::from("/project/.mcp.json"), r#"{"mcpServers":{"s1":{}}}"#.to_string());
        let mut artifact = make_mcp_artifact();
        artifact.metadata.raw_content = None;

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        assert!(fs
            .get_written(Path::new("/ai/project-mcp-servers/.mcp.json"))
            .is_some_and(|c| c.contains("mcpServers")));
    }

    #[test]
    fn emit_mcp_no_raw_content_no_source_errors() {
        let fs = MockFs::new();
        let mut artifact = make_mcp_artifact();
        artifact.metadata.raw_content = None;

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err());
    }

    #[test]
    fn emit_hooks_no_raw_content_falls_back_to_source() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/project/.claude/settings.json"),
            r#"{"hooks":{"PreToolUse":[]}}"#.to_string(),
        );
        let mut artifact = make_hook_artifact();
        artifact.metadata.raw_content = None;

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        assert!(fs.get_written(Path::new("/ai/project-hooks/hooks/hooks.json")).is_some());
    }

    #[test]
    fn generate_plugin_json_agent_kind() {
        let json = generate_plugin_json("test", &ArtifactMetadata::default(), &ArtifactKind::Agent);
        assert!(json.contains("\"agents\": \"./agents/\""));
    }

    #[test]
    fn generate_plugin_json_mcp_kind() {
        let json =
            generate_plugin_json("test", &ArtifactMetadata::default(), &ArtifactKind::McpServer);
        assert!(json.contains("\"mcpServers\": \"./.mcp.json\""));
    }

    #[test]
    fn generate_plugin_json_hook_kind() {
        let json = generate_plugin_json("test", &ArtifactMetadata::default(), &ArtifactKind::Hook);
        assert!(json.contains("\"hooks\": \"./hooks/hooks.json\""));
    }

    #[test]
    fn generate_plugin_json_output_style_kind() {
        let json =
            generate_plugin_json("test", &ArtifactMetadata::default(), &ArtifactKind::OutputStyle);
        assert!(json.contains("\"outputStyles\": \"./\""));
    }

    #[test]
    fn generate_manifest_agent_kind() {
        let artifact = make_agent_artifact();
        let manifest = generate_plugin_manifest(&artifact, "reviewer");
        assert!(manifest.contains("type = \"agent\""));
        assert!(manifest.contains("agents = [\"agents/reviewer.md\"]"));
    }

    #[test]
    fn generate_manifest_mcp_kind() {
        let artifact = make_mcp_artifact();
        let manifest = generate_plugin_manifest(&artifact, "project-mcp-servers");
        assert!(manifest.contains("type = \"mcp\""));
        assert!(manifest.contains("mcp_servers = [\".mcp.json\"]"));
    }

    #[test]
    fn generate_manifest_hook_kind() {
        let artifact = make_hook_artifact();
        let manifest = generate_plugin_manifest(&artifact, "project-hooks");
        assert!(manifest.contains("type = \"hook\""));
        assert!(manifest.contains("hooks = [\"hooks/hooks.json\"]"));
    }

    #[test]
    fn generate_manifest_output_style_kind() {
        let artifact = make_output_style_artifact();
        let manifest = generate_plugin_manifest(&artifact, "concise");
        assert!(manifest.contains("type = \"composite\""));
        assert!(manifest.contains("output_styles = [\"concise.md\"]"));
    }

    #[test]
    fn emit_package_plugin_output_style_only() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/output-styles/concise.md"), "Be concise.".to_string());

        let artifact = make_output_style_artifact();
        let result = emit_package_plugin(
            "styles",
            &[artifact],
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        let toml = fs.get_written(Path::new("/ai/styles/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("type = \"composite\"")));
        assert!(toml.as_ref().is_some_and(|c| c.contains("output_styles =")));
    }

    #[test]
    fn emit_package_plugin_mcp_only() {
        let fs = MockFs::new();

        let mcp = make_mcp_artifact();
        let result =
            emit_package_plugin("mcp", &[mcp], Path::new("/ai"), true, ".claude-plugin", &fs);
        assert!(result.is_ok());

        let toml = fs.get_written(Path::new("/ai/mcp/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| c.contains("type = \"mcp\"")));
    }

    #[test]
    fn emit_package_plugin_unsafe_plugin_name() {
        let fs = MockFs::new();
        let result =
            emit_package_plugin("../evil", &[], Path::new("/ai"), true, ".claude-plugin", &fs);
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert!(actions.iter().any(|a| matches!(a, Action::Skipped { .. })));
    }

    #[test]
    fn emit_package_plugin_unsafe_artifact_name() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy".to_string());
        let mut artifact = make_skill_artifact();
        artifact.name = "../bad".to_string();
        let result =
            emit_package_plugin("auth", &[artifact], Path::new("/ai"), true, ".claude-plugin", &fs);
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert!(actions.iter().any(|a| matches!(a, Action::Skipped { .. })));
    }

    #[test]
    fn emit_plugin_with_name_unsafe_plugin_name() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy".to_string());
        let artifact = make_skill_artifact();
        let result = emit_plugin_with_name(
            &artifact,
            "../evil",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert!(actions.iter().any(|a| matches!(a, Action::Skipped { .. })));
    }

    #[test]
    fn emit_plugin_with_name_unsafe_artifact_name() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/skills/deploy/SKILL.md"), "Deploy".to_string());
        let mut artifact = make_skill_artifact();
        artifact.name = "a/b".to_string();
        let result = emit_plugin_with_name(
            &artifact,
            "plugin",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert!(actions.iter().any(|a| matches!(a, Action::Skipped { .. })));
    }

    // =====================================================================
    // Tests for hook command path rewriting
    // =====================================================================

    #[test]
    fn rewrite_hook_command_paths_rewrites_relative() {
        let content = r#"{"hooks":{"PreToolUse":[{"type":"command","command":"./scripts/check.sh --strict"}]}}"#;
        let result =
            rewrite_hook_command_paths(content, Path::new("/project/.claude/settings.json"));
        // The relative ./scripts/check.sh should no longer appear as-is
        assert!(!result.contains("\"./scripts/check.sh"));
        assert!(result.contains("check.sh"));
        assert!(result.contains("--strict"));
    }

    #[test]
    fn rewrite_hook_command_paths_leaves_absolute_alone() {
        let content =
            r#"{"hooks":{"PreToolUse":[{"type":"command","command":"/usr/bin/check --strict"}]}}"#;
        let result =
            rewrite_hook_command_paths(content, Path::new("/project/.claude/settings.json"));
        assert!(result.contains("/usr/bin/check"));
    }

    #[test]
    fn rewrite_hook_command_paths_leaves_bare_commands() {
        let content =
            r#"{"hooks":{"PreToolUse":[{"type":"command","command":"echo hello world"}]}}"#;
        let result =
            rewrite_hook_command_paths(content, Path::new("/project/.claude/settings.json"));
        assert!(result.contains("echo hello world"));
    }

    #[test]
    fn rewrite_hook_command_paths_invalid_json() {
        let content = "not json at all";
        let result =
            rewrite_hook_command_paths(content, Path::new("/project/.claude/settings.json"));
        assert_eq!(result, "not json at all");
    }

    #[test]
    fn rewrite_hook_command_paths_no_args() {
        let content =
            r#"{"hooks":{"PreToolUse":[{"type":"command","command":"./scripts/run.sh"}]}}"#;
        let result =
            rewrite_hook_command_paths(content, Path::new("/project/.claude/settings.json"));
        assert!(!result.contains("\"./scripts/run.sh\""));
        assert!(result.contains("run.sh"));
    }

    #[test]
    fn rewrite_hook_command_paths_nested_arrays() {
        let content = r#"{"hooks":{"PreToolUse":[{"type":"command","command":"./a.sh"},{"type":"command","command":"./b.sh"}]}}"#;
        let result =
            rewrite_hook_command_paths(content, Path::new("/project/.claude/settings.json"));
        // Both should be rewritten
        assert!(!result.contains("\"./a.sh\""));
        assert!(!result.contains("\"./b.sh\""));
    }

    #[test]
    fn rewrite_single_command_with_slash_path() {
        let result = rewrite_single_command("scripts/check.sh --flag", Path::new("/project"));
        assert!(!result.starts_with("scripts/check.sh"));
        assert!(result.contains("check.sh"));
        assert!(result.contains("--flag"));
    }

    #[test]
    fn rewrite_single_command_bare_command_unchanged() {
        let result = rewrite_single_command("echo hello", Path::new("/project"));
        assert_eq!(result, "echo hello");
    }

    #[test]
    fn generate_plugin_json_multi_composite() {
        let kinds = vec![ArtifactKind::Skill, ArtifactKind::Agent, ArtifactKind::OutputStyle];
        let json = generate_plugin_json_multi("test", &ArtifactMetadata::default(), &kinds);
        assert!(json.contains("\"skills\""));
        assert!(json.contains("\"agents\""));
        assert!(json.contains("\"outputStyles\""));
        assert!(!json.contains("\"mcpServers\""));
        assert!(!json.contains("\"hooks\""));
    }

    #[test]
    fn generate_plugin_json_multi_all_kinds() {
        let kinds = vec![
            ArtifactKind::Skill,
            ArtifactKind::Command,
            ArtifactKind::Agent,
            ArtifactKind::McpServer,
            ArtifactKind::Hook,
            ArtifactKind::OutputStyle,
        ];
        let json = generate_plugin_json_multi("test", &ArtifactMetadata::default(), &kinds);
        assert!(json.contains("\"skills\""));
        assert!(json.contains("\"agents\""));
        assert!(json.contains("\"mcpServers\""));
        assert!(json.contains("\"hooks\""));
        assert!(json.contains("\"outputStyles\""));
    }

    #[test]
    fn generate_plugin_json_valid_json_roundtrip() {
        let metadata = ArtifactMetadata {
            description: Some("Deploy app".to_string()),
            ..ArtifactMetadata::default()
        };
        let json = generate_plugin_json("test", &metadata, &ArtifactKind::Skill);
        let parsed: serde_json::Value = serde_json::from_str(&json).ok().unwrap_or_default();
        assert_eq!(
            parsed.get("description").and_then(serde_json::Value::as_str),
            Some("Deploy app")
        );
        assert_eq!(parsed.get("name").and_then(serde_json::Value::as_str), Some("test"));
    }

    #[test]
    fn generate_plugin_json_description_with_special_chars() {
        let metadata = ArtifactMetadata {
            description: Some("She said \"hello\" and \\backslash".to_string()),
            ..ArtifactMetadata::default()
        };
        let json = generate_plugin_json("test", &metadata, &ArtifactKind::Skill);
        let parsed: serde_json::Value = serde_json::from_str(&json).ok().unwrap_or_default();
        assert_eq!(
            parsed.get("description").and_then(serde_json::Value::as_str),
            Some("She said \"hello\" and \\backslash")
        );
    }

    #[test]
    fn generate_manifest_valid_toml_roundtrip() {
        let artifact = Artifact {
            kind: ArtifactKind::Skill,
            name: "deploy".to_string(),
            source_path: PathBuf::from("/src"),
            files: vec![PathBuf::from("SKILL.md")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                description: Some("Deploy app".to_string()),
                ..ArtifactMetadata::default()
            },
        };
        let manifest = generate_plugin_manifest(&artifact, "deploy");
        let parsed: toml::Value =
            toml::from_str(&manifest).ok().unwrap_or(toml::Value::Table(Default::default()));
        let desc =
            parsed.get("package").and_then(|p| p.get("description")).and_then(toml::Value::as_str);
        assert_eq!(desc, Some("Deploy app"));
    }

    // =====================================================================
    // Tests for LspServer and Extension artifact emission
    // =====================================================================

    fn make_lsp_artifact() -> Artifact {
        Artifact {
            kind: ArtifactKind::LspServer,
            name: "project-lsp".to_string(),
            source_path: PathBuf::from("/project/.github/lsp.json"),
            files: Vec::new(),
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("project-lsp".to_string()),
                description: Some("LSP server config".to_string()),
                raw_content: Some(r#"{"servers":{"rust-analyzer":{}}}"#.to_string()),
                ..ArtifactMetadata::default()
            },
        }
    }

    fn make_extension_artifact() -> Artifact {
        Artifact {
            kind: ArtifactKind::Extension,
            name: "my-ext".to_string(),
            source_path: PathBuf::from("/project/.github/extensions/my-ext"),
            files: vec![PathBuf::from("config.json"), PathBuf::from("index.js")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("my-ext".to_string()),
                description: Some("Extension: my-ext".to_string()),
                raw_content: Some(r#"{"name":"my-ext"}"#.to_string()),
                ..ArtifactMetadata::default()
            },
        }
    }

    #[test]
    fn emit_plugin_lsp_server_writes_lsp_json() {
        let fs = MockFs::new();
        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_lsp_artifact();
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        let lsp_content = fs.get_written(Path::new("/ai/project-lsp/lsp.json"));
        assert!(lsp_content.as_ref().is_some_and(|c| c.contains("rust-analyzer")));

        let json = fs.get_written(Path::new("/ai/project-lsp/.claude-plugin/plugin.json"));
        assert!(json.as_ref().is_some_and(|c| c.contains("\"lspServers\"")));
    }

    #[test]
    fn emit_plugin_extension_writes_config_and_files() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/project/.github/extensions/my-ext/config.json"),
            r#"{"name":"my-ext"}"#.to_string(),
        );
        fs.files.insert(
            PathBuf::from("/project/.github/extensions/my-ext/index.js"),
            "console.log('ext');".to_string(),
        );

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_extension_artifact();
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        // config.json should be written from raw_content
        let config = fs.get_written(Path::new("/ai/my-ext/extensions/my-ext/config.json"));
        assert!(config.as_ref().is_some_and(|c| c.contains("my-ext")));

        // index.js should be copied (config.json skipped in file loop to avoid double-write)
        let index = fs.get_written(Path::new("/ai/my-ext/extensions/my-ext/index.js"));
        assert!(index.as_ref().is_some_and(|c| c.contains("console.log")));

        let json = fs.get_written(Path::new("/ai/my-ext/.claude-plugin/plugin.json"));
        assert!(json.as_ref().is_some_and(|c| c.contains("\"extensions\"")));
    }

    #[test]
    fn emit_lsp_config_no_raw_content_falls_back_to_source() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/project/.github/lsp.json"),
            r#"{"servers":{"ts":{}}}"#.to_string(),
        );
        let mut artifact = make_lsp_artifact();
        artifact.metadata.raw_content = None;

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        assert!(fs
            .get_written(Path::new("/ai/project-lsp/lsp.json"))
            .is_some_and(|c| c.contains("ts")));
    }

    #[test]
    fn emit_extension_files_no_raw_content_copies_all_files() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/project/.github/extensions/my-ext/config.json"),
            r#"{"name":"my-ext"}"#.to_string(),
        );
        fs.files.insert(
            PathBuf::from("/project/.github/extensions/my-ext/index.js"),
            "console.log('ext');".to_string(),
        );

        let mut artifact = make_extension_artifact();
        artifact.metadata.raw_content = None;

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        // Without raw_content, config.json is not written as config; both files are just copied
        let config = fs.get_written(Path::new("/ai/my-ext/extensions/my-ext/config.json"));
        assert!(config.is_some());
        let index = fs.get_written(Path::new("/ai/my-ext/extensions/my-ext/index.js"));
        assert!(index.is_some());
    }

    /// When `raw_content` is set but a non-config file appears *before* the config
    /// file in `artifact.files`, the `find_map` loop must visit at least one file
    /// whose name is NOT in `config_candidates` (False branch at line 603) before
    /// finding the config file (True branch).  Placing `index.js` first guarantees
    /// this ordering.
    #[test]
    fn emit_extension_files_non_config_before_config_covers_false_branch() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/project/.github/extensions/my-ext/index.js"),
            "console.log('ext');".to_string(),
        );
        fs.files.insert(
            PathBuf::from("/project/.github/extensions/my-ext/config.json"),
            r#"{"name":"my-ext"}"#.to_string(),
        );

        // Place the non-config file first so find_map evaluates it (False) before
        // reaching the config file (True).
        let mut artifact = make_extension_artifact();
        artifact.files = vec![PathBuf::from("index.js"), PathBuf::from("config.json")];

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        // config.json written from raw_content
        let config = fs.get_written(Path::new("/ai/my-ext/extensions/my-ext/config.json"));
        assert!(config.as_ref().is_some_and(|c| c.contains("my-ext")));

        // index.js copied (not skipped, since it is not the config source)
        let index = fs.get_written(Path::new("/ai/my-ext/extensions/my-ext/index.js"));
        assert!(index.as_ref().is_some_and(|c| c.contains("console.log")));
    }

    #[test]
    fn emit_plugin_with_name_lsp_server() {
        let fs = MockFs::new();
        let artifact = make_lsp_artifact();
        let result = emit_plugin_with_name(
            &artifact,
            "project-lsp",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        assert!(fs.get_written(Path::new("/ai/project-lsp/lsp.json")).is_some());
    }

    #[test]
    fn emit_plugin_with_name_extension() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/project/.github/extensions/my-ext/index.js"),
            "console.log('ext');".to_string(),
        );

        let artifact = make_extension_artifact();
        let result = emit_plugin_with_name(
            &artifact,
            "my-ext",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        assert!(fs.get_written(Path::new("/ai/my-ext/extensions/my-ext/config.json")).is_some());
    }

    #[test]
    fn emit_package_plugin_lsp_and_extension() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/project/.github/extensions/my-ext/index.js"),
            "console.log('ext');".to_string(),
        );

        let lsp = make_lsp_artifact();
        let ext = make_extension_artifact();
        let result = emit_package_plugin(
            "copilot",
            &[lsp, ext],
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());

        assert!(fs.get_written(Path::new("/ai/copilot/lsp.json")).is_some());
        assert!(fs.get_written(Path::new("/ai/copilot/extensions/my-ext/config.json")).is_some());

        // lsp.json and extensions/ should NOT end up in output_styles
        let toml = fs.get_written(Path::new("/ai/copilot/aipm.toml"));
        assert!(toml.as_ref().is_some_and(|c| !c.contains("output_styles")));
    }

    #[test]
    fn generate_plugin_json_lsp_kind() {
        let json =
            generate_plugin_json("test", &ArtifactMetadata::default(), &ArtifactKind::LspServer);
        assert!(json.contains("\"lspServers\": \"./lsp.json\""));
    }

    #[test]
    fn generate_plugin_json_extension_kind() {
        let json =
            generate_plugin_json("test", &ArtifactMetadata::default(), &ArtifactKind::Extension);
        assert!(json.contains("\"extensions\": \"./extensions/\""));
    }

    #[test]
    fn generate_manifest_description_with_special_chars() {
        let artifact = Artifact {
            kind: ArtifactKind::Agent,
            name: "reviewer".to_string(),
            source_path: PathBuf::from("/src"),
            files: vec![],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                description: Some("She said \"hello\" and \\backslash".to_string()),
                ..ArtifactMetadata::default()
            },
        };
        let manifest = generate_plugin_manifest(&artifact, "reviewer");
        let parsed: toml::Value =
            toml::from_str(&manifest).ok().unwrap_or(toml::Value::Table(Default::default()));
        let desc =
            parsed.get("package").and_then(|p| p.get("description")).and_then(toml::Value::as_str);
        assert_eq!(desc, Some("She said \"hello\" and \\backslash"));
    }

    #[test]
    fn emit_associated_other_file() {
        let mut fs = MockFs::new();
        fs.exists.insert(PathBuf::from("/src/scripts/helper.sh"));
        fs.files
            .insert(PathBuf::from("/src/scripts/helper.sh"), "#!/bin/bash\necho hi".to_string());

        let other_files = vec![OtherFile {
            path: PathBuf::from("/src/scripts/helper.sh"),
            relative_path: PathBuf::from("scripts/helper.sh"),
            associated_artifact: Some("deploy".to_string()),
            is_external: false,
        }];

        let result = emit_other_files(&other_files, Path::new("/ai/deploy"), &fs);
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert_eq!(actions.len(), 1);
        assert!(matches!(&actions[0], Action::OtherFileMigrated { destination, .. }
            if destination == &PathBuf::from("/ai/deploy/scripts/helper.sh")));
        assert!(fs
            .written
            .lock()
            .expect("mutex")
            .contains_key(Path::new("/ai/deploy/scripts/helper.sh")));
    }

    #[test]
    fn emit_unassociated_other_file() {
        let mut fs = MockFs::new();
        fs.exists.insert(PathBuf::from("/src/README.md"));
        fs.files.insert(PathBuf::from("/src/README.md"), "# Readme".to_string());

        let other_files = vec![OtherFile {
            path: PathBuf::from("/src/README.md"),
            relative_path: PathBuf::from("README.md"),
            associated_artifact: None,
            is_external: false,
        }];

        let result = emit_other_files(&other_files, Path::new("/ai/plugin"), &fs);
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert_eq!(actions.len(), 1);
        assert!(matches!(&actions[0], Action::OtherFileMigrated { destination, .. }
            if destination == &PathBuf::from("/ai/plugin/README.md")));
    }

    #[test]
    fn emit_skips_external() {
        let fs = MockFs::new();

        let other_files = vec![OtherFile {
            path: PathBuf::from("/project/scripts/build.sh"),
            relative_path: PathBuf::from("../../scripts/build.sh"),
            associated_artifact: Some("deploy".to_string()),
            is_external: true,
        }];

        let result = emit_other_files(&other_files, Path::new("/ai/deploy"), &fs);
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert_eq!(actions.len(), 1);
        assert!(matches!(&actions[0], Action::ExternalReferenceDetected { .. }));
        // No files should have been written
        assert!(fs.written.lock().expect("mutex").is_empty());
    }

    #[test]
    fn emit_other_file_collision_avoidance() {
        let mut fs = MockFs::new();
        fs.exists.insert(PathBuf::from("/src/README.md"));
        fs.files.insert(PathBuf::from("/src/README.md"), "# A".to_string());
        fs.exists.insert(PathBuf::from("/src/sub/README.md"));
        fs.files.insert(PathBuf::from("/src/sub/README.md"), "# B".to_string());

        let other_files = vec![
            OtherFile {
                path: PathBuf::from("/src/README.md"),
                relative_path: PathBuf::from("README.md"),
                associated_artifact: None,
                is_external: false,
            },
            OtherFile {
                path: PathBuf::from("/src/sub/README.md"),
                relative_path: PathBuf::from("sub/README.md"),
                associated_artifact: None,
                is_external: false,
            },
        ];

        let result = emit_other_files(&other_files, Path::new("/ai/plugin"), &fs);
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert_eq!(actions.len(), 2);
        // Second file should be renamed to avoid collision
        let dests: Vec<_> = actions
            .iter()
            .filter_map(|a| match a {
                Action::OtherFileMigrated { destination, .. } => Some(destination.clone()),
                _ => None,
            })
            .collect();
        assert!(dests.contains(&PathBuf::from("/ai/plugin/README.md")));
        assert!(dests.contains(&PathBuf::from("/ai/plugin/README-1.md")));
    }

    #[test]
    fn emit_other_file_nonexistent_skips_write() {
        // File doesn't exist — fs.exists returns false, no write happens
        let fs = MockFs::new();

        let other_files = vec![OtherFile {
            path: PathBuf::from("/src/missing.txt"),
            relative_path: PathBuf::from("missing.txt"),
            associated_artifact: None,
            is_external: false,
        }];

        let result = emit_other_files(&other_files, Path::new("/ai/plugin"), &fs);
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert_eq!(actions.len(), 1);
        assert!(fs.written.lock().expect("mutex").is_empty());
    }

    #[test]
    fn emit_other_file_collision_no_extension() {
        // Collision avoidance for files without an extension
        let mut fs = MockFs::new();
        fs.exists.insert(PathBuf::from("/src/Makefile"));
        fs.files.insert(PathBuf::from("/src/Makefile"), "all:".to_string());
        fs.exists.insert(PathBuf::from("/src/sub/Makefile"));
        fs.files.insert(PathBuf::from("/src/sub/Makefile"), "build:".to_string());

        let other_files = vec![
            OtherFile {
                path: PathBuf::from("/src/Makefile"),
                relative_path: PathBuf::from("Makefile"),
                associated_artifact: None,
                is_external: false,
            },
            OtherFile {
                path: PathBuf::from("/src/sub/Makefile"),
                relative_path: PathBuf::from("sub/Makefile"),
                associated_artifact: None,
                is_external: false,
            },
        ];

        let result = emit_other_files(&other_files, Path::new("/ai/plugin"), &fs);
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert_eq!(actions.len(), 2);
        let dests: Vec<_> = actions
            .iter()
            .filter_map(|a| match a {
                Action::OtherFileMigrated { destination, .. } => Some(destination.clone()),
                _ => None,
            })
            .collect();
        assert!(dests.contains(&PathBuf::from("/ai/plugin/Makefile")));
        assert!(dests.contains(&PathBuf::from("/ai/plugin/Makefile-1")));
    }

    #[test]
    fn emit_other_file_collision_avoidance_via_fs_exists() {
        // Covers the True branch of `fs.exists(&plugin_dir.join(&final_name))` in the
        // collision-avoidance while loop (line 800). A file already exists at the target
        // path in the filesystem (put there by some other mechanism), so the name must be
        // suffixed with a counter even though `used_names` does not yet contain it.
        let mut fs = MockFs::new();
        // Source file to migrate
        fs.exists.insert(PathBuf::from("/src/README.md"));
        fs.files.insert(PathBuf::from("/src/README.md"), "# Source".to_string());
        // Pre-existing file at the target location in the plugin directory
        fs.exists.insert(PathBuf::from("/ai/plugin/README.md"));

        let other_files = vec![OtherFile {
            path: PathBuf::from("/src/README.md"),
            relative_path: PathBuf::from("README.md"),
            associated_artifact: None,
            is_external: false,
        }];

        let result = emit_other_files(&other_files, Path::new("/ai/plugin"), &fs);
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert_eq!(actions.len(), 1);
        // The file must be renamed because README.md already exists in the plugin dir
        let dests: Vec<_> = actions
            .iter()
            .filter_map(|a| match a {
                Action::OtherFileMigrated { destination, .. } => Some(destination.clone()),
                _ => None,
            })
            .collect();
        assert!(dests.contains(&PathBuf::from("/ai/plugin/README-1.md")));
    }

    #[test]
    fn emit_external_without_association_no_action() {
        // External file with no associated artifact — no ExternalReferenceDetected action
        let fs = MockFs::new();

        let other_files = vec![OtherFile {
            path: PathBuf::from("/project/scripts/build.sh"),
            relative_path: PathBuf::from("../../scripts/build.sh"),
            associated_artifact: None,
            is_external: true,
        }];

        let result = emit_other_files(&other_files, Path::new("/ai/deploy"), &fs);
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert!(actions.is_empty());
    }

    #[test]
    fn emit_package_plugin_deduplicates_source_paths() {
        // Two artifacts sharing the same source_path — only one PluginCreated action
        // should be recorded. Covers the False branch of `seen_sources.insert()` at
        // emit_package_plugin where a duplicate source path is skipped.
        let mut fs = MockFs::new();
        let shared_source = PathBuf::from("/src/skills/multi");
        fs.files.insert(shared_source.join("SKILL.md"), "# Skill A".to_string());
        fs.files.insert(shared_source.join("extra.md"), "# Extra".to_string());

        let artifact_a = Artifact {
            kind: ArtifactKind::Skill,
            name: "skill-a".to_string(),
            source_path: shared_source.clone(),
            files: vec![PathBuf::from("SKILL.md")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata::default(),
        };
        let artifact_b = Artifact {
            kind: ArtifactKind::Skill,
            name: "skill-b".to_string(),
            source_path: shared_source.clone(),
            files: vec![PathBuf::from("extra.md")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata::default(),
        };

        let result = emit_package_plugin(
            "multi",
            &[artifact_a, artifact_b],
            Path::new("/ai"),
            false,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        let actions = result.unwrap();

        // Only one PluginCreated action — duplicate source path must be deduplicated
        let plugin_created: Vec<_> =
            actions.iter().filter(|a| matches!(a, Action::PluginCreated { .. })).collect();
        assert_eq!(
            plugin_created.len(),
            1,
            "expected exactly one PluginCreated action for shared source path, got {}",
            plugin_created.len()
        );
    }

    #[test]
    fn emit_unassociated_collision_via_dest_exists() {
        // A file already exists at the destination path (in fs.exists) but has NOT
        // been seen before (used_names is empty).  This exercises the
        // `fs.exists(&plugin_dir.join(&final_name))` True branch of the
        // collision-avoidance while loop, which is distinct from the
        // `used_names.contains(&final_name)` branch covered by other tests.
        let mut fs = MockFs::new();
        // Source file to migrate
        fs.exists.insert(PathBuf::from("/src/config.json"));
        fs.files.insert(PathBuf::from("/src/config.json"), r#"{"key": "value"}"#.to_string());
        // Pre-existing file in the destination directory with the same name
        fs.exists.insert(PathBuf::from("/ai/plugin/config.json"));

        let other_files = vec![OtherFile {
            path: PathBuf::from("/src/config.json"),
            relative_path: PathBuf::from("config.json"),
            associated_artifact: None,
            is_external: false,
        }];

        let result = emit_other_files(&other_files, Path::new("/ai/plugin"), &fs);
        assert!(result.is_ok());
        let actions = result.ok().unwrap_or_default();
        assert_eq!(actions.len(), 1);
        // The file must be renamed to avoid the collision with the pre-existing destination
        assert!(
            matches!(&actions[0], Action::OtherFileMigrated { destination, .. }
                if destination == &PathBuf::from("/ai/plugin/config-1.json")),
            "expected destination /ai/plugin/config-1.json, got: {:?}",
            actions
        );
    }

    // -------------------------------------------------------------------
    // rewrite_hook_command_paths edge cases (branch coverage)
    // -------------------------------------------------------------------

    #[test]
    fn rewrite_hook_command_paths_no_grandparent_skips_rewrite() {
        // When source_path has no grandparent (e.g. bare "settings.json"),
        // project_root resolves to None and the `if let Some(root)` branch
        // is NOT taken — commands are left as-is.
        let content =
            r#"{"hooks":{"PreToolUse":[{"type":"command","command":"./scripts/run.sh"}]}}"#;
        let result = rewrite_hook_command_paths(content, Path::new("settings.json"));
        // Without a project root the relative path must remain unchanged.
        assert!(
            result.contains("./scripts/run.sh"),
            "expected unchanged relative path, got: {result}"
        );
    }

    #[test]
    fn rewrite_hook_command_paths_command_type_without_command_key() {
        // Object has "type":"command" but no "command" key — the
        // `if let Some(cmd_val) = map.get_mut("command")` None-branch is taken.
        let content = r#"{"hooks":{"PreToolUse":[{"type":"command","matcher":"*"}]}}"#;
        let result =
            rewrite_hook_command_paths(content, Path::new("/project/.claude/settings.json"));
        // Should round-trip without panicking; "type" key must still be present.
        assert!(result.contains("\"command\""), "expected 'type' field preserved: {result}");
    }

    #[test]
    fn rewrite_hook_command_paths_command_value_not_a_string() {
        // Object has "type":"command" and "command" but the value is a number,
        // so `cmd_val.as_str()` returns None — the inner None-branch is taken.
        let content = r#"{"hooks":{"PreToolUse":[{"type":"command","command":42}]}}"#;
        let result =
            rewrite_hook_command_paths(content, Path::new("/project/.claude/settings.json"));
        // The numeric command must be preserved unchanged.
        assert!(result.contains("42"), "expected numeric command preserved: {result}");
    }

    #[test]
    fn hook_artifact_with_metadata_hooks_does_not_double_write_hooks_json() {
        // A Hook artifact that also has `metadata.hooks` set.
        // Step 3 (emit_hooks_config) writes hooks/hooks.json from raw_content.
        // Step 5 must skip writing again because `artifact.kind == ArtifactKind::Hook`,
        // covering the `false` branch of `if artifact.kind != ArtifactKind::Hook`.
        let fs = MockFs::new();
        let artifact = Artifact {
            kind: ArtifactKind::Hook,
            name: "my-hooks".to_string(),
            source_path: PathBuf::from("/project/.claude/settings.json"),
            files: Vec::new(),
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                raw_content: Some(
                    r#"{"hooks":{"PreToolUse":[{"type":"command","command":"echo hi"}]}}"#
                        .to_string(),
                ),
                // Setting hooks triggers the `if let Some(ref hooks_yaml)` guard
                // at step 5; kind==Hook must cause the inner body to be skipped.
                hooks: Some("PreToolUse:\n  - type: command\n    command: echo hi\n".to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0u32;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            false,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok(), "emit_plugin should succeed: {result:?}");

        // hooks/hooks.json must exist (written by step 3 via raw_content)
        let hooks_path = Path::new("/ai/my-hooks/hooks/hooks.json");
        assert!(
            fs.get_written(hooks_path).is_some(),
            "hooks/hooks.json should have been written by emit_hooks_config"
        );
    }

    #[test]
    fn emit_extension_files_skips_unreadable_file_with_warning() {
        // Extension artifact has two files: config.json (written from raw_content)
        // and index.js (missing from fs). The missing-file Err branch in
        // emit_extension_files should be hit and the function should still succeed.
        let fs = MockFs::new();
        // Only index.js is NOT inserted into the mock fs — simulating an unreadable file.
        // config.json is handled via raw_content and skipped in the copy loop.
        let artifact = Artifact {
            kind: ArtifactKind::Extension,
            name: "my-ext".to_string(),
            source_path: PathBuf::from("/project/.github/extensions/my-ext"),
            files: vec![PathBuf::from("config.json"), PathBuf::from("index.js")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("my-ext".to_string()),
                description: Some("Extension: my-ext".to_string()),
                raw_content: Some(r#"{"name":"my-ext"}"#.to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        // The function succeeds even though index.js could not be read.
        assert!(result.is_ok(), "emit_plugin should succeed despite unreadable file: {result:?}");

        // config.json written from raw_content
        let config = fs.get_written(Path::new("/ai/my-ext/extensions/my-ext/config.json"));
        assert!(config.as_ref().is_some_and(|c| c.contains("my-ext")));

        // index.js was NOT written (it was silently skipped)
        let index = fs.get_written(Path::new("/ai/my-ext/extensions/my-ext/index.js"));
        assert!(index.is_none(), "unreadable file should not be written");
    }

    #[test]
    fn emit_extension_files_absolute_path_dest_has_no_parent() {
        // When artifact.files contains an absolute path (e.g. PathBuf::from("/")),
        // Rust's Path::join replaces the base, so ext_dir.join("/") == PathBuf::from("/").
        // PathBuf::from("/").parent() is None, which covers the False (None) branch of
        // `if let Some(parent) = dest.parent()` in emit_extension_files.
        let mut fs = MockFs::new();
        // Make the absolute "source" path readable so we enter the Ok(content) branch.
        fs.files.insert(PathBuf::from("/"), "root content".to_string());

        let artifact = Artifact {
            kind: ArtifactKind::Extension,
            name: "my-ext".to_string(),
            source_path: PathBuf::from("/project/.github/extensions/my-ext"),
            // Absolute path: source_path.join("/") == "/" (readable),
            // ext_dir.join("/") == "/" (no parent → False branch at line 671).
            files: vec![PathBuf::from("/")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("my-ext".to_string()),
                description: Some("Extension with absolute file entry".to_string()),
                raw_content: None,
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(
            result.is_ok(),
            "emit_plugin should succeed even when dest.parent() is None: {result:?}"
        );
    }

    #[test]
    fn emit_other_files_skips_non_regular_file() {
        // A file that exists (in fs.exists) but is NOT a regular file (not in fs.files)
        // should be skipped with a warn and NOT produce an OtherFileMigrated action.
        let mut fs = MockFs::new();
        // Path exists on the filesystem but is a non-regular file (symlink to dir, etc.)
        fs.exists.insert(PathBuf::from("/src/link"));
        // Deliberately NOT inserting into fs.files — is_file() returns false

        let other_files = vec![OtherFile {
            path: PathBuf::from("/src/link"),
            relative_path: PathBuf::from("link"),
            associated_artifact: None,
            is_external: false,
        }];

        let result = emit_other_files(&other_files, Path::new("/ai/plugin"), &fs);
        assert!(result.is_ok(), "should succeed even when non-regular file is skipped");
        let actions = result.ok().unwrap_or_default();
        // Non-regular file is skipped — no OtherFileMigrated action emitted
        assert!(
            actions.is_empty(),
            "expected no actions for skipped non-regular file, got: {actions:?}"
        );
        // Nothing should have been written
        assert!(
            fs.written.lock().expect("mutex").is_empty(),
            "non-regular file should not be written"
        );
    }

    #[test]
    fn emit_skill_files_skips_non_regular_file_entry() {
        // A skill artifact with two files: one regular (in fs.files), one non-regular
        // (not in fs.files — is_file() returns false). The non-regular file must be
        // skipped with a warn; the regular file must still be emitted.
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/SKILL.md"),
            "---\nname: deploy\ndescription: Deploy\n---\nContent".to_string(),
        );
        // "nonfile.bin" is intentionally NOT in fs.files → is_file() returns false

        let artifact = Artifact {
            kind: ArtifactKind::Skill,
            name: "deploy".to_string(),
            source_path: PathBuf::from("/src/skills/deploy"),
            files: vec![PathBuf::from("SKILL.md"), PathBuf::from("nonfile.bin")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("deploy".to_string()),
                description: Some("Deploy".to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok(), "emit_plugin should succeed when non-regular file is skipped");
        // SKILL.md was emitted
        assert!(
            fs.get_written(Path::new("/ai/deploy/skills/deploy/SKILL.md")).is_some(),
            "SKILL.md should have been written"
        );
        // nonfile.bin was NOT written (skipped as non-regular file)
        assert!(
            fs.get_written(Path::new("/ai/deploy/skills/deploy/nonfile.bin")).is_none(),
            "nonfile.bin should not be written"
        );
    }

    #[test]
    fn copy_referenced_scripts_skips_non_regular_file() {
        // A script that exists (in fs.exists) but is not a regular file (not in fs.files).
        // The script must be skipped with a warn and NOT copied to the plugin directory.
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/SKILL.md"),
            "---\nname: deploy\ndescription: Deploy\n---\nContent".to_string(),
        );
        // Script path exists on filesystem but is a non-regular file
        fs.exists.insert(PathBuf::from("/src/skills/deploy/scripts/setup.sh"));
        // NOT in fs.files → is_file() returns false

        let artifact = Artifact {
            kind: ArtifactKind::Skill,
            name: "deploy".to_string(),
            source_path: PathBuf::from("/src/skills/deploy"),
            files: vec![PathBuf::from("SKILL.md")],
            referenced_scripts: vec![PathBuf::from("scripts/setup.sh")],
            metadata: ArtifactMetadata {
                name: Some("deploy".to_string()),
                description: Some("Deploy".to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok(), "emit_plugin should succeed when non-regular script is skipped");
        // Script was NOT copied (skipped as non-regular file)
        assert!(
            fs.get_written(Path::new("/ai/deploy/scripts/setup.sh")).is_none(),
            "non-regular script should not be copied"
        );
    }

    // --- map_err error-path tests ---
    // These cover the closure bodies inside .map_err() that only execute on IO errors.

    #[test]
    fn emit_command_as_skill_returns_error_on_read_failure() {
        // Command artifact where source_path is not in fs.files → read_to_string fails
        // → the map_err closure body executes.
        let fs = MockFs::new();
        let artifact = make_command_artifact(); // source_path: /src/commands/review.md

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when command source file is unreadable");
    }

    #[test]
    fn emit_skill_files_returns_error_on_read_failure() {
        // Skill file is "regular" (is_file returns true via fail_read_path) but
        // read_to_string fails → the read map_err closure body executes.
        let fs = MockFs::new();
        let skill_md = PathBuf::from("/src/skills/deploy/SKILL.md");
        fs.set_fail_read(skill_md);

        let artifact = make_skill_artifact(); // files: [SKILL.md]
        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when skill file is unreadable");
    }

    #[test]
    fn emit_skill_files_returns_error_on_write_failure() {
        // Skill file reads fine, but writing the destination fails.
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/SKILL.md"),
            "---\nname: deploy\n---\nContent".to_string(),
        );
        fs.set_fail_write(PathBuf::from("/ai/deploy/skills/deploy/SKILL.md"));

        let artifact = make_skill_artifact();
        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when skill file write fails");
    }

    #[test]
    fn emit_agent_files_returns_error_on_read_failure() {
        // Agent artifact where source_path is not in fs.files → read_to_string fails.
        let fs = MockFs::new();
        let artifact = Artifact {
            kind: ArtifactKind::Agent,
            name: "my-agent".to_string(),
            source_path: PathBuf::from("/src/agents/my-agent.md"),
            files: Vec::new(),
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("my-agent".to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when agent source file is unreadable");
    }

    #[test]
    fn emit_agent_files_returns_error_on_write_failure() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/agents/my-agent.md"), "# My Agent".to_string());
        fs.set_fail_write(PathBuf::from("/ai/my-agent/agents/my-agent.md"));

        let artifact = Artifact {
            kind: ArtifactKind::Agent,
            name: "my-agent".to_string(),
            source_path: PathBuf::from("/src/agents/my-agent.md"),
            files: Vec::new(),
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("my-agent".to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when agent file write fails");
    }

    #[test]
    fn emit_mcp_config_returns_error_on_read_failure() {
        // McpServer artifact with raw_content: None and no source file → read fails.
        let fs = MockFs::new();
        let artifact = Artifact {
            kind: ArtifactKind::McpServer,
            name: "my-mcp".to_string(),
            source_path: PathBuf::from("/src/.mcp.json"),
            files: Vec::new(),
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("my-mcp".to_string()),
                raw_content: None,
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when mcp source file is unreadable");
    }

    #[test]
    fn emit_hooks_config_returns_error_on_read_failure() {
        // Hook artifact with raw_content: None and no source file → read fails.
        let fs = MockFs::new();
        let artifact = Artifact {
            kind: ArtifactKind::Hook,
            name: "my-hooks".to_string(),
            source_path: PathBuf::from("/src/hooks.json"),
            files: Vec::new(),
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("my-hooks".to_string()),
                raw_content: None,
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when hooks source file is unreadable");
    }

    #[test]
    fn emit_output_style_returns_error_on_read_failure() {
        let fs = MockFs::new();
        let artifact = Artifact {
            kind: ArtifactKind::OutputStyle,
            name: "concise".to_string(),
            source_path: PathBuf::from("/src/styles/concise.md"),
            files: Vec::new(),
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("concise".to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when output style source file is unreadable");
    }

    #[test]
    fn emit_output_style_returns_error_on_write_failure() {
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/styles/concise.md"), "Be concise.".to_string());
        fs.set_fail_write(PathBuf::from("/ai/concise/concise.md"));

        let artifact = Artifact {
            kind: ArtifactKind::OutputStyle,
            name: "concise".to_string(),
            source_path: PathBuf::from("/src/styles/concise.md"),
            files: Vec::new(),
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("concise".to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when output style write fails");
    }

    #[test]
    fn emit_lsp_config_returns_error_on_read_failure() {
        // LspServer artifact with raw_content: None and no source file → read fails.
        let fs = MockFs::new();
        let artifact = Artifact {
            kind: ArtifactKind::LspServer,
            name: "my-lsp".to_string(),
            source_path: PathBuf::from("/src/lsp.json"),
            files: Vec::new(),
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("my-lsp".to_string()),
                raw_content: None,
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when lsp source file is unreadable");
    }

    #[test]
    fn copy_referenced_scripts_returns_error_on_read_failure() {
        // Script exists and is_file returns true (via fail_read_path), but read fails.
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/SKILL.md"),
            "---\nname: deploy\n---\nRun `${CLAUDE_SKILL_DIR}/scripts/run.sh`".to_string(),
        );
        let script_path = PathBuf::from("/src/skills/deploy/scripts/run.sh");
        fs.exists.insert(script_path.clone());
        fs.set_fail_read(script_path);

        let artifact = Artifact {
            kind: ArtifactKind::Skill,
            name: "deploy".to_string(),
            source_path: PathBuf::from("/src/skills/deploy"),
            files: vec![PathBuf::from("SKILL.md")],
            referenced_scripts: vec![PathBuf::from("scripts/run.sh")],
            metadata: ArtifactMetadata {
                name: Some("deploy".to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when referenced script is unreadable");
    }

    #[test]
    fn copy_referenced_scripts_returns_error_on_write_failure() {
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/SKILL.md"),
            "---\nname: deploy\n---\nRun `${CLAUDE_SKILL_DIR}/scripts/run.sh`".to_string(),
        );
        let script_path = PathBuf::from("/src/skills/deploy/scripts/run.sh");
        fs.exists.insert(script_path.clone());
        fs.files.insert(script_path, "#!/bin/bash\necho hello".to_string());
        fs.set_fail_write(PathBuf::from("/ai/deploy/scripts/run.sh"));

        let artifact = Artifact {
            kind: ArtifactKind::Skill,
            name: "deploy".to_string(),
            source_path: PathBuf::from("/src/skills/deploy"),
            files: vec![PathBuf::from("SKILL.md")],
            referenced_scripts: vec![PathBuf::from("scripts/run.sh")],
            metadata: ArtifactMetadata {
                name: Some("deploy".to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when script write fails");
    }

    #[test]
    fn copy_referenced_scripts_dest_without_parent_skips_create_dir() {
        // When a referenced_script is an absolute path ("/"), joining it with `scripts_dir`
        // produces "/" itself (absolute path overrides the base). "/" has no parent, so the
        // `if let Some(parent) = dest.parent()` check evaluates to None — covering the
        // previously-untested False branch in `copy_referenced_scripts`.
        let mut fs = MockFs::new();
        // "/" is both the source resolved by `source_path.join("/")` and the dest.
        fs.files.insert(PathBuf::from("/"), "#!/bin/sh\necho hello".to_string());
        fs.exists.insert(PathBuf::from("/"));

        let artifact = Artifact {
            kind: ArtifactKind::Skill,
            name: "deploy".to_string(),
            source_path: PathBuf::from("/src/skills/deploy"),
            files: Vec::new(),
            referenced_scripts: vec![PathBuf::from("/")],
            metadata: ArtifactMetadata {
                name: Some("deploy".to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            false,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok(), "emit_plugin should succeed when dest has no parent: {result:?}");
    }

    #[test]
    fn emit_other_files_returns_error_on_read_failure() {
        // OtherFile where path is "regular" (is_file=true via fail_read_path) but read fails.
        let mut fs = MockFs::new();
        let file_path = PathBuf::from("/src/readme.md");
        fs.exists.insert(file_path.clone());
        fs.set_fail_read(file_path.clone());

        let other_file = OtherFile {
            path: file_path,
            relative_path: PathBuf::from("readme.md"),
            is_external: false,
            associated_artifact: None,
        };

        let result = emit_other_files(&[other_file], Path::new("/ai/plugin"), &fs);
        assert!(result.is_err(), "should fail when other file is unreadable");
    }

    #[test]
    fn emit_other_files_returns_error_on_write_failure() {
        let mut fs = MockFs::new();
        let file_path = PathBuf::from("/src/readme.md");
        fs.exists.insert(file_path.clone());
        fs.files.insert(file_path.clone(), "# Readme".to_string());
        fs.set_fail_write(PathBuf::from("/ai/plugin/readme.md"));

        let other_file = OtherFile {
            path: file_path,
            relative_path: PathBuf::from("readme.md"),
            is_external: false,
            associated_artifact: None,
        };

        let result = emit_other_files(&[other_file], Path::new("/ai/plugin"), &fs);
        assert!(result.is_err(), "should fail when other file write fails");
    }

    #[test]
    fn emit_skill_file_skips_non_regular_file() {
        // Arrange: artifact lists SKILL.md in files, but the path is NOT added to
        // fs.files.  MockFs::is_file returns false for any path absent from its
        // files map, simulating a directory or symlink at that location.
        let fs = MockFs::new();
        let artifact = Artifact {
            kind: ArtifactKind::Skill,
            name: "deploy".to_string(),
            source_path: PathBuf::from("/src/skills/deploy"),
            files: vec![PathBuf::from("SKILL.md")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("deploy".to_string()),
                description: Some("Deploy app".to_string()),
                ..ArtifactMetadata::default()
            },
        };
        let existing = HashSet::new();
        let mut counter = 0;

        // Act: emit_plugin must succeed even though SKILL.md is not a regular file
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            false,
            ".claude-plugin",
            &fs,
        );
        assert!(
            result.is_ok(),
            "emit_plugin should succeed when file is skipped: {:?}",
            result.err()
        );

        // Assert: the non-regular file was silently skipped (not written)
        assert!(
            fs.get_written(Path::new("/ai/deploy/skills/deploy/SKILL.md")).is_none(),
            "non-regular file should have been skipped, not written"
        );
        // plugin.json should still be generated
        assert!(
            fs.get_written(Path::new("/ai/deploy/.claude-plugin/plugin.json")).is_some(),
            "plugin.json should be written even when skill file is skipped"
        );
    }

    #[test]
    fn emit_package_plugin_shared_source_path_deduplicates_plugin_created() {
        // Two artifacts sharing the same source_path exercise the False branch of
        // `seen_sources.insert(artifact.source_path.clone())` (line ~434), ensuring
        // that only one PluginCreated action is emitted per unique source path.
        let mut fs = MockFs::new();
        fs.files.insert(PathBuf::from("/src/shared/SKILL.md"), "# Shared skill".to_string());

        let artifact1 = Artifact {
            kind: ArtifactKind::Skill,
            name: "deploy".to_string(),
            source_path: PathBuf::from("/src/shared"),
            files: vec![PathBuf::from("SKILL.md")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata::default(),
        };
        let artifact2 = Artifact {
            kind: ArtifactKind::Skill,
            name: "monitor".to_string(),
            source_path: PathBuf::from("/src/shared"), // same source_path
            files: vec![PathBuf::from("SKILL.md")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata::default(),
        };

        let result = emit_package_plugin(
            "bundle",
            &[artifact1, artifact2],
            Path::new("/ai"),
            false,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok(), "emit_package_plugin should succeed: {:?}", result.err());
        let actions = result.unwrap();
        // Only one PluginCreated action should be emitted despite two artifacts,
        // because both share the same source_path (deduplication).
        assert_eq!(
            actions.len(),
            1,
            "expected exactly 1 action for shared source_path, got {}",
            actions.len()
        );
    }

    /// Covers the `None` branch of `if let Some(parent) = dest.parent()` at
    /// line 788 in `emit_other_files`.
    ///
    /// When an associated file's `relative_path` is an absolute path (e.g. `/`),
    /// `plugin_dir.join("/")` evaluates to `/` on Unix, and `Path::new("/").parent()`
    /// returns `None` — so `create_dir_all` is silently skipped.
    #[test]
    fn emit_other_files_associated_with_root_relative_path_skips_create_dir() {
        let fs = MockFs::new();
        // relative_path "/" causes plugin_dir.join("/") = "/" on Unix → parent = None.
        let other_file = OtherFile {
            path: PathBuf::from("/nonexistent/file.txt"),
            relative_path: PathBuf::from("/"),
            associated_artifact: Some("my-plugin".to_string()),
            is_external: false,
        };

        let result = emit_other_files(&[other_file], Path::new("/ai/plugin"), &fs);
        // The function must succeed and emit exactly one OtherFileMigrated action.
        assert!(result.is_ok(), "emit_other_files should succeed: {:?}", result.err());
        let actions = result.ok().unwrap_or_default();
        assert_eq!(actions.len(), 1);
        // Destination resolves to "/" because an absolute relative_path overrides base.
        assert!(
            matches!(&actions[0], Action::OtherFileMigrated { destination, .. }
                if *destination == PathBuf::from("/")),
            "expected destination '/', got: {:?}",
            actions
        );
    }

    /// Covers the `True` branch of `if !is_safe_path_segment(&artifact.name)` at
    /// line 39 in `emit_plugin`: an artifact whose name contains a path separator or
    /// is `".."` is rejected with a `Skipped` action instead of being emitted.
    #[test]
    fn emit_plugin_unsafe_name_is_skipped() {
        let fs = MockFs::new();
        let existing = HashSet::new();
        let mut counter = 0u32;

        // ".." is not a safe path segment — triggers the unsafe-name guard.
        let artifact = Artifact {
            kind: ArtifactKind::Skill,
            name: "..".to_string(),
            source_path: PathBuf::from("/src/skills/evil"),
            files: Vec::new(),
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata::default(),
        };

        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            false,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok(), "emit_plugin should return Ok even for unsafe names");
        let (name, actions) = result.ok().unwrap_or_else(|| ("".to_string(), Vec::new()));
        assert_eq!(name, "..");
        assert_eq!(actions.len(), 1, "expected exactly one Skipped action");
        assert!(fs.written.lock().expect("mutex").is_empty(), "no files should be written");
    }

    /// Covers the `Err` branch of `fs.write_file(...).map_err(...)` inside
    /// `emit_mcp_config` (line ~559). When MockFs is configured to deny writes to the
    /// `.mcp.json` destination, the `map_err` closure executes and `emit_plugin` returns
    /// an `Err` wrapping the io error.
    #[test]
    fn emit_mcp_config_returns_error_on_write_failure() {
        let fs = MockFs::new();
        fs.set_fail_write(PathBuf::from("/ai/project-mcp-servers/.mcp.json"));

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_mcp_artifact();
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when .mcp.json write is denied");
    }

    /// Covers the `Err` branch of `fs.write_file(...).map_err(...)` inside
    /// `emit_lsp_config` (line ~618). When MockFs is configured to deny writes to the
    /// `lsp.json` destination, the `map_err` closure executes and `emit_plugin` returns
    /// an `Err` wrapping the io error.
    #[test]
    fn emit_lsp_config_returns_error_on_write_failure() {
        let fs = MockFs::new();
        fs.set_fail_write(PathBuf::from("/ai/project-lsp/lsp.json"));

        let existing = HashSet::new();
        let mut counter = 0;
        let artifact = make_lsp_artifact();
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_err(), "should fail when lsp.json write is denied");
    }

    /// Covers the `None` arm of `file.relative_path.file_name().map_or_else(...)` at
    /// line 794 in `emit_other_files`. When `relative_path` is `".."`, `file_name()`
    /// returns `None`, so the fallback uses `to_string_lossy()` of the full path as
    /// the destination name.
    #[test]
    fn emit_other_files_unassociated_no_filename_component_uses_string_lossy() {
        let fs = MockFs::new();
        // ".." has no file_name() component, triggering the None branch.
        let other_file = OtherFile {
            path: PathBuf::from("/src/.."),
            relative_path: PathBuf::from(".."),
            associated_artifact: None,
            is_external: false,
        };

        let result = emit_other_files(&[other_file], Path::new("/ai/plugin"), &fs);
        assert!(result.is_ok(), "emit_other_files should succeed: {:?}", result.err());
        let actions = result.ok().unwrap_or_default();
        assert_eq!(actions.len(), 1);
        // Destination is plugin_dir joined with the string-lossy fallback ".."
        assert!(
            matches!(&actions[0], Action::OtherFileMigrated { destination, .. }
                if *destination == PathBuf::from("/ai/plugin/..")),
            "expected destination '/ai/plugin/..', got: {:?}",
            actions
        );
    }

    /// Covers the `None` arm of `project_root.map_or_else(...)` at line ~711 inside
    /// `copy_referenced_scripts`. When a Hook artifact's `source_path` is only one level
    /// deep (e.g. `/settings.json`), `.parent()` returns `/` and
    /// `Path::parent(Path::new("/"))` returns `None`, so `project_root` is `None`. The
    /// fallback `|| artifact.source_path.join(&normalized)` is used as the script source.
    #[test]
    fn copy_referenced_scripts_hook_shallow_source_path_uses_fallback() {
        let mut fs = MockFs::new();
        // Source path only 1 level deep: parent is "/" and "/".parent() is None.
        let script_source = PathBuf::from("/settings.json/run.sh");
        fs.exists.insert(script_source.clone());
        fs.files.insert(script_source, "#!/bin/sh\necho hello".to_string());

        let artifact = Artifact {
            kind: ArtifactKind::Hook,
            name: "shallow-hook".to_string(),
            source_path: PathBuf::from("/settings.json"),
            files: Vec::new(),
            referenced_scripts: vec![PathBuf::from("run.sh")],
            metadata: ArtifactMetadata {
                name: Some("shallow-hook".to_string()),
                raw_content: Some(
                    r#"{"hooks":{"PreToolUse":[{"type":"command","command":"run.sh"}]}}"#
                        .to_string(),
                ),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            false,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok(), "emit_plugin should succeed with shallow hook source: {result:?}");
        // The script is copied to /ai/shallow-hook/scripts/run.sh
        assert!(
            fs.get_written(Path::new("/ai/shallow-hook/scripts/run.sh")).is_some(),
            "script should have been copied to the plugin scripts dir"
        );
    }

    #[test]
    fn emit_plugin_with_name_rejects_unsafe_plugin_name() {
        // Covers the True branch of `if !is_safe_path_segment(plugin_name)` in
        // `emit_plugin_with_name`: when the plugin name contains path separators or
        // reserved segments, the function returns a Skipped action without writing files.
        let fs = MockFs::new();
        let artifact = make_skill_artifact();
        let result =
            emit_plugin_with_name(&artifact, "..", Path::new("/ai"), true, ".claude-plugin", &fs)
                .ok()
                .unwrap_or_default();
        assert!(result.iter().any(|a| matches!(a, Action::Skipped { .. })));
        assert!(fs.get_written(Path::new("/ai/../aipm.toml")).is_none());
    }

    #[test]
    fn emit_plugin_with_name_rejects_unsafe_artifact_name() {
        // Covers the True branch of `if !is_safe_path_segment(&artifact.name)` in
        // `emit_plugin_with_name`: when the artifact name contains path separators,
        // the function returns a Skipped action without writing files.
        let fs = MockFs::new();
        let mut artifact = make_skill_artifact();
        artifact.name = "a/b".to_string();
        let result = emit_plugin_with_name(
            &artifact,
            "safe-plugin",
            Path::new("/ai"),
            true,
            ".claude-plugin",
            &fs,
        )
        .ok()
        .unwrap_or_default();
        assert!(result.iter().any(|a| matches!(a, Action::Skipped { .. })));
        assert!(fs.get_written(Path::new("/ai/safe-plugin/aipm.toml")).is_none());
    }

    #[test]
    fn emit_skill_files_copies_non_referenced_scripts_file() {
        // Covers the False branch of `referenced.contains(file.as_path())` in
        // `emit_skill_files` (line 135). A file whose path begins with `scripts/`
        // but is NOT in `referenced_scripts` must NOT be skipped — it should be
        // copied into the skill directory alongside other skill files.
        let mut fs = MockFs::new();
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/SKILL.md"),
            "---\nname: deploy\ndescription: Deploy\n---\nContent".to_string(),
        );
        fs.files.insert(
            PathBuf::from("/src/skills/deploy/scripts/helper.sh"),
            "#!/bin/bash\necho helper".to_string(),
        );

        let artifact = Artifact {
            kind: ArtifactKind::Skill,
            name: "deploy".to_string(),
            source_path: PathBuf::from("/src/skills/deploy"),
            // scripts/helper.sh is under scripts/ but NOT in referenced_scripts
            files: vec![PathBuf::from("SKILL.md"), PathBuf::from("scripts/helper.sh")],
            referenced_scripts: Vec::new(),
            metadata: ArtifactMetadata {
                name: Some("deploy".to_string()),
                description: Some("Deploy".to_string()),
                ..ArtifactMetadata::default()
            },
        };

        let existing = HashSet::new();
        let mut counter = 0;
        let result = emit_plugin(
            &artifact,
            Path::new("/ai"),
            &existing,
            &mut counter,
            true,
            ".claude-plugin",
            &fs,
        );
        assert!(result.is_ok());
        // scripts/helper.sh is in scripts/ but not referenced → it must be copied
        assert!(fs.get_written(Path::new("/ai/deploy/skills/deploy/scripts/helper.sh")).is_some());
    }

    #[test]
    fn rewrite_single_command_with_dot_slash_prefix() {
        // Covers the False branch of `!script.starts_with("./")` in
        // `rewrite_single_command` (line 999). When the script starts with "./"
        // the early-return is NOT taken and the path is rewritten to absolute.
        let result = rewrite_single_command("./run.sh --verbose", Path::new("/project"));
        assert!(!result.starts_with("./"));
        assert!(result.contains("run.sh"));
        assert!(result.contains("--verbose"));
    }
}
