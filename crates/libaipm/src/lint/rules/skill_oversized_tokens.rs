//! Rule: `skill/oversized-tokens` — SKILL.md exceeds 5000 token estimate.
//!
//! Token count is estimated as `ceil(char_count / 4)`, a reasonable
//! approximation for English text with GPT-style tokenizers.

use std::path::Path;

use crate::fs::Fs;
use crate::lint::diagnostic::{Diagnostic, Severity};
use crate::lint::rule::Rule;
use crate::lint::Error;

/// Recommended maximum token count for a SKILL.md file.
const MAX_TOKENS: usize = 5000;

/// Approximate token count from character length (ceil(chars / 4)).
const fn estimate_tokens(char_count: usize) -> usize {
    char_count.div_ceil(4)
}

/// Checks that SKILL.md files stay under the recommended token budget.
pub struct OversizedTokens;

impl Rule for OversizedTokens {
    fn id(&self) -> &'static str {
        "skill/oversized-tokens"
    }

    fn name(&self) -> &'static str {
        "oversized skill (token estimate)"
    }

    fn default_severity(&self) -> Severity {
        Severity::Warning
    }

    fn help_url(&self) -> Option<&'static str> {
        Some("https://github.com/TheLarkInn/aipm/blob/main/docs/rules/skill/oversized-tokens.md")
    }

    fn help_text(&self) -> Option<&'static str> {
        Some("reduce file content below 5000 tokens")
    }

    fn check_file(&self, file_path: &Path, fs: &dyn Fs) -> Result<Vec<Diagnostic>, Error> {
        let Some((source_type, skill)) = super::read_skill_preamble(file_path, fs) else {
            return Ok(vec![]);
        };
        let tokens = estimate_tokens(skill.content.len());
        if tokens <= MAX_TOKENS {
            return Ok(vec![]);
        }
        Ok(vec![Diagnostic {
            rule_id: self.id().to_string(),
            severity: self.default_severity(),
            message: format!(
                "SKILL.md exceeds recommended {MAX_TOKENS} token limit (~{tokens} tokens)",
            ),
            file_path: skill.path,
            line: Some(1),
            col: None,
            end_line: None,
            end_col: None,
            source_type,
            help_text: None,
            help_url: None,
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lint::rules::test_helpers::MockFs;

    #[test]
    fn estimate_tokens_basic() {
        assert_eq!(estimate_tokens(0), 0);
        assert_eq!(estimate_tokens(4), 1);
        assert_eq!(estimate_tokens(5), 2);
        assert_eq!(estimate_tokens(20000), 5000);
        assert_eq!(estimate_tokens(20001), 5001);
    }

    #[test]
    fn check_file_no_file_returns_empty() {
        let fs = MockFs::new();
        let result = OversizedTokens.check_file(Path::new(".ai/p/skills/s/SKILL.md"), &fs);
        assert!(result.is_ok());
        assert!(result.ok().unwrap_or_default().is_empty());
    }

    #[test]
    fn check_file_under_limit_no_diagnostic() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/skills/s/SKILL.md");
        fs.exists.insert(path.clone());
        fs.files.insert(path.clone(), "---\nname: s\n---\nshort body".to_string());

        let result = OversizedTokens.check_file(&path, &fs);
        assert!(result.is_ok());
        assert!(result.ok().unwrap_or_default().is_empty());
    }

    #[test]
    fn check_file_over_limit_diagnostic() {
        let mut fs = MockFs::new();
        let path = std::path::PathBuf::from(".ai/p/skills/s/SKILL.md");
        // 5000 tokens * 4 chars/token = 20000 chars; exceed by 1
        let content = format!("---\nname: s\n---\n{}", "x".repeat(20001));
        fs.exists.insert(path.clone());
        fs.files.insert(path.clone(), content);

        let result = OversizedTokens.check_file(&path, &fs);
        assert!(result.is_ok());
        let diags = result.ok().unwrap_or_default();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].rule_id, "skill/oversized-tokens");
        assert!(diags[0].message.contains("5000 token limit"));
    }
}
