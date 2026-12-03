//! Auto-fix support for lint rules.
//!
//! Currently supports fixing `skill/name-too-long` by truncating the name
//! to the maximum allowed length.

use std::fmt::Write;
use std::path::Path;

use crate::fs::Fs;

/// Result of an auto-fix run.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Files that were modified.
    pub fixed: Vec<Fixed>,
}

/// A single file that was auto-fixed.
#[derive(Debug)]
pub struct Fixed {
    /// Path to the fixed file.
    pub path: std::path::PathBuf,
    /// Description of what was fixed.
    pub description: String,
}

/// Run auto-fixes on discovered skill files in the given directory.
///
/// Currently fixes:
/// - `skill/name-too-long`: truncates the name field to 64 characters
///
/// # Errors
///
/// Returns an error on I/O failures.
pub fn fix(dir: &Path, fs: &dyn Fs) -> Result<Outcome, super::Error> {
    let mut result = Outcome::default();

    let discover_opts = crate::discovery::DiscoverOptions {
        max_depth: None,
        source_filter: None,
        follow_symlinks: false,
    };
    let discovered = crate::discovery::discover(dir, &discover_opts, fs)?;

    for feature in &discovered.features {
        if feature.kind != crate::discovery::FeatureKind::Skill {
            continue;
        }
        fix_skill_name(&feature.path, fs, &mut result)?;
    }

    Ok(result)
}

/// Fix a single skill file's name if it exceeds the maximum length.
fn fix_skill_name(path: &Path, fs: &dyn Fs, result: &mut Outcome) -> Result<(), super::Error> {
    let max_len = libaipm_engine_spec::constraints::PLUGIN_NAME_MAX_LEN;
    let Ok(content) = fs.read_to_string(path) else {
        return Ok(());
    };

    let Ok(Some(fm)) = crate::frontmatter::parse(&content) else {
        return Ok(());
    };

    let Some(name) = fm.fields.get("name") else {
        return Ok(());
    };

    if name.len() <= max_len {
        return Ok(());
    }

    let truncated = &name[..max_len];
    let mut new_content = String::new();
    for (i, line) in content.lines().enumerate() {
        if i > 0 {
            new_content.push('\n');
        }
        let line_num = i + 1;
        if fm.field_lines.get("name").copied() == Some(line_num) {
            let _ = write!(new_content, "name: {truncated}");
        } else {
            new_content.push_str(line);
        }
    }
    if content.ends_with('\n') {
        new_content.push('\n');
    }

    fs.write_file(path, new_content.as_bytes())?;
    result.fixed.push(Fixed {
        path: path.to_path_buf(),
        description: format!("truncated name to {max_len} characters"),
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lint::rules::test_helpers::MockFs;

    #[test]
    fn fix_skill_name_no_file() {
        let fs = MockFs::new();
        let mut result = Outcome::default();
        let r = fix_skill_name(Path::new(".ai/p/skills/s/SKILL.md"), &fs, &mut result);
        assert!(r.is_ok());
        assert!(result.fixed.is_empty());
    }

    #[test]
    fn fix_skill_name_short_name_no_change() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/skills/s/SKILL.md");
        fs.exists.insert(path.clone());
        fs.files.insert(path.clone(), "---\nname: short\n---\nbody\n".to_string());

        let mut result = Outcome::default();
        let r = fix_skill_name(&path, &fs, &mut result);
        assert!(r.is_ok());
        assert!(result.fixed.is_empty());
    }

    #[test]
    fn fix_skill_name_long_name_truncated() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/skills/s/SKILL.md");
        let long_name = "a".repeat(65);
        fs.exists.insert(path.clone());
        fs.files.insert(path.clone(), format!("---\nname: {long_name}\n---\nbody\n"));

        let mut result = Outcome::default();
        let r = fix_skill_name(&path, &fs, &mut result);
        assert!(r.is_ok());
        assert_eq!(result.fixed.len(), 1);
        assert!(result.fixed[0].description.contains("truncated"));
    }

    #[test]
    fn fix_skill_name_no_frontmatter() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/skills/s/SKILL.md");
        fs.exists.insert(path.clone());
        fs.files.insert(path.clone(), "no frontmatter here".to_string());

        let mut result = Outcome::default();
        let r = fix_skill_name(&path, &fs, &mut result);
        assert!(r.is_ok());
        assert!(result.fixed.is_empty());
    }

    #[test]
    fn fix_skill_name_frontmatter_without_name_field() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/skills/s/SKILL.md");
        fs.exists.insert(path.clone());
        fs.files.insert(path.clone(), "---\ntitle: hello\n---\nbody\n".to_string());

        let mut result = Outcome::default();
        let r = fix_skill_name(&path, &fs, &mut result);
        assert!(r.is_ok());
        assert!(result.fixed.is_empty());
    }

    #[test]
    fn fix_skill_name_long_name_no_trailing_newline() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/skills/s/SKILL.md");
        let long_name = "b".repeat(65);
        fs.exists.insert(path.clone());
        fs.files.insert(path.clone(), format!("---\nname: {long_name}\n---\nbody"));

        let mut result = Outcome::default();
        let r = fix_skill_name(&path, &fs, &mut result);
        assert!(r.is_ok());
        assert_eq!(result.fixed.len(), 1);
        let first = result.fixed.first();
        assert!(first.is_some());
        assert!(first.map_or(false, |f| f.description.contains("truncated")));
    }
}
