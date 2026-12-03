//! Publish pipeline — validates and scores plugin packages.
//!
//! The publish flow runs lint, computes a quality score, and (in the future)
//! uploads the package to a registry. Currently the registry upload is a stub.

use std::path::Path;

use crate::fs::Fs;
use crate::lint;

/// Error type for publish operations.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Lint found quality issues that block publishing.
    #[error("package has quality issues")]
    QualityIssues {
        /// The lint outcome with diagnostics.
        diagnostics: Vec<lint::Diagnostic>,
    },
    /// Lint engine error.
    #[error(transparent)]
    Lint(#[from] lint::Error),
    /// I/O error.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Quality score for a package.
#[derive(Debug, Clone)]
pub struct QualityScore {
    /// Total score (0-100).
    pub total: u32,
    /// Individual criteria that contributed to the score.
    pub criteria: Vec<ScoredCriterion>,
}

/// A single criterion contributing to the quality score.
#[derive(Debug, Clone)]
pub struct ScoredCriterion {
    /// Machine-readable criterion ID.
    pub id: String,
    /// Human-readable label.
    pub label: String,
    /// Points awarded (0 or the criterion's max).
    pub points: u32,
    /// Maximum points for this criterion.
    pub max_points: u32,
}

/// Result of a successful publish operation.
#[derive(Debug)]
pub struct Outcome {
    /// Quality score computed for the package.
    pub score: QualityScore,
}

/// Publish a package from the given directory.
///
/// Runs lint first. If any errors are found, returns
/// [`Error::QualityIssues`]. Otherwise computes and returns a quality score.
///
/// # Errors
///
/// Returns an error if lint finds issues or if an I/O error occurs.
pub fn publish(dir: &Path, fs: &dyn Fs) -> Result<Outcome, Error> {
    let config = lint::config::Config::default();
    let opts = lint::Options { dir: dir.to_path_buf(), source: None, config, max_depth: None };

    let outcome = lint::lint(&opts, fs)?;

    if outcome.error_count > 0 || outcome.warning_count > 0 {
        return Err(Error::QualityIssues { diagnostics: outcome.diagnostics });
    }

    let score = compute_quality_score(dir, fs);

    Ok(Outcome { score })
}

/// Compute a quality score for the package at the given directory.
///
/// Checks for:
/// - description in aipm.toml manifest (20 points)
/// - LICENSE file (20 points)
/// - README.md (20 points)
/// - examples directory with files (20 points)
/// - environment dependencies declared in manifest (20 points)
#[must_use]
pub fn compute_quality_score(dir: &Path, fs: &dyn Fs) -> QualityScore {
    let mut criteria = Vec::new();

    // Check for description in manifest
    let has_description =
        fs.read_to_string(&dir.join("aipm.toml")).is_ok_and(|c| c.contains("description"));
    criteria.push(ScoredCriterion {
        id: "has description".to_string(),
        label: "has description".to_string(),
        points: if has_description { 20 } else { 0 },
        max_points: 20,
    });

    // Check for LICENSE file
    let has_license = fs.exists(&dir.join("LICENSE"))
        || fs.exists(&dir.join("LICENSE.md"))
        || fs.exists(&dir.join("LICENSE.txt"));
    criteria.push(ScoredCriterion {
        id: "has license".to_string(),
        label: "has license".to_string(),
        points: if has_license { 20 } else { 0 },
        max_points: 20,
    });

    // Check for README
    let has_readme = fs.exists(&dir.join("README.md"))
        || fs.exists(&dir.join("README"))
        || fs.exists(&dir.join("README.txt"));
    criteria.push(ScoredCriterion {
        id: "has readme".to_string(),
        label: "has readme".to_string(),
        points: if has_readme { 20 } else { 0 },
        max_points: 20,
    });

    // Check for examples
    let has_examples = fs.exists(&dir.join("examples"));
    criteria.push(ScoredCriterion {
        id: "has examples".to_string(),
        label: "has examples".to_string(),
        points: if has_examples { 20 } else { 0 },
        max_points: 20,
    });

    // Check for env deps in manifest
    let has_env_deps = fs
        .read_to_string(&dir.join("aipm.toml"))
        .is_ok_and(|c| c.contains("[environment]") || c.contains("environment."));
    criteria.push(ScoredCriterion {
        id: "has env deps".to_string(),
        label: "has env deps".to_string(),
        points: if has_env_deps { 20 } else { 0 },
        max_points: 20,
    });

    let total = criteria.iter().map(|c| c.points).sum();

    QualityScore { total, criteria }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lint::rules::test_helpers::MockFs;

    #[test]
    fn compute_quality_score_empty_dir() {
        let fs = MockFs::new();
        let score = compute_quality_score(Path::new("/empty"), &fs);
        assert_eq!(score.total, 0);
        assert_eq!(score.criteria.len(), 5);
    }

    #[test]
    fn compute_quality_score_has_description() {
        let mut fs = MockFs::new();
        let dir = std::path::PathBuf::from("/pkg");
        fs.files.insert(
            dir.join("aipm.toml"),
            "[package]\nname = \"test\"\ndescription = \"A test\"\n".to_string(),
        );
        let score = compute_quality_score(&dir, &fs);
        assert!(score.criteria.iter().any(|c| c.id == "has description" && c.points == 20));
    }

    #[test]
    fn compute_quality_score_has_license() {
        let mut fs = MockFs::new();
        let dir = std::path::PathBuf::from("/pkg");
        fs.exists.insert(dir.join("LICENSE"));
        let score = compute_quality_score(&dir, &fs);
        assert!(score.criteria.iter().any(|c| c.id == "has license" && c.points == 20));
    }

    #[test]
    fn compute_quality_score_has_readme() {
        let mut fs = MockFs::new();
        let dir = std::path::PathBuf::from("/pkg");
        fs.exists.insert(dir.join("README.md"));
        let score = compute_quality_score(&dir, &fs);
        assert!(score.criteria.iter().any(|c| c.id == "has readme" && c.points == 20));
    }

    #[test]
    fn compute_quality_score_has_examples() {
        let mut fs = MockFs::new();
        let dir = std::path::PathBuf::from("/pkg");
        fs.exists.insert(dir.join("examples"));
        let score = compute_quality_score(&dir, &fs);
        assert!(score.criteria.iter().any(|c| c.id == "has examples" && c.points == 20));
    }

    #[test]
    fn compute_quality_score_has_env_deps() {
        let mut fs = MockFs::new();
        let dir = std::path::PathBuf::from("/pkg");
        fs.files.insert(
            dir.join("aipm.toml"),
            "[package]\nname = \"test\"\n\n[environment]\nnode = \">=18\"\n".to_string(),
        );
        let score = compute_quality_score(&dir, &fs);
        assert!(score.criteria.iter().any(|c| c.id == "has env deps" && c.points == 20));
    }

    #[test]
    fn compute_quality_score_full_marks() {
        let mut fs = MockFs::new();
        let dir = std::path::PathBuf::from("/pkg");
        fs.files.insert(
            dir.join("aipm.toml"),
            "[package]\nname = \"test\"\ndescription = \"desc\"\n\n[environment]\nnode = \">=18\"\n"
                .to_string(),
        );
        fs.exists.insert(dir.join("LICENSE"));
        fs.exists.insert(dir.join("README.md"));
        fs.exists.insert(dir.join("examples"));
        let score = compute_quality_score(&dir, &fs);
        assert_eq!(score.total, 100);
    }

    #[test]
    fn quality_score_criteria_count() {
        let fs = MockFs::new();
        let score = compute_quality_score(Path::new("/pkg"), &fs);
        assert_eq!(score.criteria.len(), 5);
        for c in &score.criteria {
            assert_eq!(c.max_points, 20);
        }
    }

    #[test]
    fn publish_returns_quality_issues_on_lint_warnings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();

        // SKILL.md without description triggers skill/missing-description (Warning)
        let skill_dir = root.join(".ai").join("plugin").join("skills").join("default");
        std::fs::create_dir_all(&skill_dir).expect("create skill dir");
        let path = skill_dir.join("SKILL.md");
        std::fs::write(path, "---\nname: test\n---\nbody").expect("write skill");

        let result = publish(root, &crate::fs::Real);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(matches!(err, Error::QualityIssues { .. }));
    }

    #[test]
    fn compute_quality_score_has_license_md() {
        let mut fs = MockFs::new();
        let dir = std::path::PathBuf::from("/pkg");
        fs.exists.insert(dir.join("LICENSE.md"));
        let score = compute_quality_score(&dir, &fs);
        assert!(score.criteria.iter().any(|c| c.id == "has license" && c.points == 20));
    }

    #[test]
    fn compute_quality_score_has_readme_no_ext() {
        let mut fs = MockFs::new();
        let dir = std::path::PathBuf::from("/pkg");
        fs.exists.insert(dir.join("README"));
        let score = compute_quality_score(&dir, &fs);
        assert!(score.criteria.iter().any(|c| c.id == "has readme" && c.points == 20));
    }
}
