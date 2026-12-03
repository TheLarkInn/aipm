//! Yank, un-yank and deprecation operations for registry packages.
//!
//! These operations mutate [`VersionEntry`] metadata in the registry index.
//! Yanking hides a version from new dependency resolutions while keeping it
//! available for existing lockfiles. Deprecation attaches a human-readable
//! warning to the entire package.

use super::error::Error;
use super::VersionEntry;

/// Result of a yank or un-yank operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationResult {
    /// Package name.
    pub name: String,
    /// Version that was yanked / un-yanked.
    pub version: String,
    /// `true` after a yank, `false` after an un-yank.
    pub yanked: bool,
}

/// Deprecation metadata attached to a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeprecationInfo {
    /// Whether the package is deprecated.
    pub deprecated: bool,
    /// Human-readable deprecation message (empty when not deprecated).
    pub message: String,
}

impl DeprecationInfo {
    /// Create deprecation info for a non-deprecated package.
    #[must_use]
    pub const fn none() -> Self {
        Self { deprecated: false, message: String::new() }
    }

    /// Create deprecation info with a message.
    #[must_use]
    pub fn with_message(message: &str) -> Self {
        Self { deprecated: true, message: message.to_string() }
    }

    /// Format a deprecation warning suitable for display during install.
    #[must_use]
    pub fn warning(&self, package_name: &str) -> Option<String> {
        if self.deprecated {
            Some(format!("warning: {package_name} is deprecated: {}", self.message))
        } else {
            None
        }
    }
}

/// Mark a version as yanked in a list of version entries.
///
/// The archive remains available so existing lockfiles can still install it,
/// but the resolver must exclude yanked versions from new resolutions.
///
/// # Errors
///
/// Returns [`Error::VersionNotFound`] if no entry matches the given version.
pub fn yank(
    entries: &mut [VersionEntry],
    name: &str,
    version: &str,
) -> Result<OperationResult, Error> {
    let entry = entries.iter_mut().find(|e| e.vers == version).ok_or_else(|| {
        Error::VersionNotFound { name: name.to_string(), version: version.to_string() }
    })?;
    entry.yanked = true;
    Ok(OperationResult { name: name.to_string(), version: version.to_string(), yanked: true })
}

/// Remove the yanked flag from a version, making it available for new resolutions.
///
/// # Errors
///
/// Returns [`Error::VersionNotFound`] if no entry matches the given version.
pub fn unyank(
    entries: &mut [VersionEntry],
    name: &str,
    version: &str,
) -> Result<OperationResult, Error> {
    let entry = entries.iter_mut().find(|e| e.vers == version).ok_or_else(|| {
        Error::VersionNotFound { name: name.to_string(), version: version.to_string() }
    })?;
    entry.yanked = false;
    Ok(OperationResult { name: name.to_string(), version: version.to_string(), yanked: false })
}

/// Create a [`DeprecationInfo`] from a deprecation command.
///
/// # Errors
///
/// Returns [`Error::PackageNotFound`] if `package_name` is empty (as a guard).
pub fn deprecate_package(package_name: &str, message: &str) -> Result<DeprecationInfo, Error> {
    if package_name.is_empty() {
        return Err(Error::PackageNotFound { name: package_name.to_string() });
    }
    Ok(DeprecationInfo::with_message(message))
}

/// Filter entries to only non-yanked versions, for use in new resolutions.
#[must_use]
pub fn available_versions(entries: &[VersionEntry]) -> Vec<&VersionEntry> {
    entries.iter().filter(|e| !e.yanked).collect()
}

/// Check whether a specific version is yanked.
///
/// Returns `None` if the version is not found.
#[must_use]
pub fn is_yanked(entries: &[VersionEntry], version: &str) -> Option<bool> {
    entries.iter().find(|e| e.vers == version).map(|e| e.yanked)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn make_entry(name: &str, vers: &str, yanked: bool) -> VersionEntry {
        VersionEntry {
            name: name.to_string(),
            vers: vers.to_string(),
            deps: vec![],
            cksum: format!("sha512-{vers}"),
            features: BTreeMap::new(),
            yanked,
        }
    }

    #[test]
    fn yank_marks_version() {
        let mut entries = vec![make_entry("pkg", "1.0.0", false)];
        let result = yank(&mut entries, "pkg", "1.0.0").unwrap();
        assert!(result.yanked);
        assert!(entries[0].yanked);
    }

    #[test]
    fn yank_nonexistent_version_errors() {
        let mut entries = vec![make_entry("pkg", "1.0.0", false)];
        let result = yank(&mut entries, "pkg", "2.0.0");
        assert!(result.is_err());
    }

    #[test]
    fn unyank_clears_flag() {
        let mut entries = vec![make_entry("pkg", "1.0.0", true)];
        let result = unyank(&mut entries, "pkg", "1.0.0").unwrap();
        assert!(!result.yanked);
        assert!(!entries[0].yanked);
    }

    #[test]
    fn unyank_nonexistent_version_errors() {
        let mut entries = vec![make_entry("pkg", "1.0.0", true)];
        let result = unyank(&mut entries, "pkg", "2.0.0");
        assert!(result.is_err());
    }

    #[test]
    fn available_versions_excludes_yanked() {
        let entries = vec![make_entry("pkg", "1.0.0", true), make_entry("pkg", "1.1.0", false)];
        let avail = available_versions(&entries);
        assert_eq!(avail.len(), 1);
        assert_eq!(avail[0].vers, "1.1.0");
    }

    #[test]
    fn available_versions_empty_when_all_yanked() {
        let entries = vec![make_entry("pkg", "1.0.0", true)];
        let avail = available_versions(&entries);
        assert!(avail.is_empty());
    }

    #[test]
    fn is_yanked_returns_status() {
        let entries = vec![make_entry("pkg", "1.0.0", true), make_entry("pkg", "1.1.0", false)];
        assert_eq!(is_yanked(&entries, "1.0.0"), Some(true));
        assert_eq!(is_yanked(&entries, "1.1.0"), Some(false));
        assert_eq!(is_yanked(&entries, "2.0.0"), None);
    }

    #[test]
    fn deprecation_info_none() {
        let info = DeprecationInfo::none();
        assert!(!info.deprecated);
        assert!(info.message.is_empty());
        assert!(info.warning("pkg").is_none());
    }

    #[test]
    fn deprecation_info_with_message() {
        let info = DeprecationInfo::with_message("Use new-plugin instead");
        assert!(info.deprecated);
        assert_eq!(info.message, "Use new-plugin instead");
        let warning = info.warning("my-plugin").unwrap();
        assert!(warning.contains("my-plugin is deprecated"));
        assert!(warning.contains("Use new-plugin instead"));
    }

    #[test]
    fn deprecate_package_creates_info() {
        let info = deprecate_package("my-plugin", "Use new-plugin").unwrap();
        assert!(info.deprecated);
        assert_eq!(info.message, "Use new-plugin");
    }

    #[test]
    fn deprecate_package_empty_name_errors() {
        let result = deprecate_package("", "msg");
        assert!(result.is_err());
    }
}
