//! Real `inquire`-backed prompt runner for TTY sessions.

use super::{
    CountValidator, PromptBackend, SharedCountValidator, SharedTextValidator, TextValidator,
};
use std::sync::Arc;

/// Runs prompts interactively via the `inquire` crate.
pub struct InquireBackend;

impl PromptBackend for InquireBackend {
    fn run_select(
        &self,
        label: &str,
        options: &[&str],
        default_index: usize,
        help: Option<&str>,
    ) -> Result<String, Box<dyn std::error::Error>> {
        let mut prompt =
            inquire::Select::new(label, options.to_vec()).with_starting_cursor(default_index);
        if let Some(h) = help {
            prompt = prompt.with_help_message(h);
        }
        let choice = prompt.prompt()?;
        Ok(choice.to_string())
    }

    fn run_confirm(
        &self,
        label: &str,
        default: bool,
        help: Option<&str>,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        let mut prompt = inquire::Confirm::new(label).with_default(default);
        if let Some(h) = help {
            prompt = prompt.with_help_message(h);
        }
        Ok(prompt.prompt()?)
    }

    fn run_text(
        &self,
        label: &str,
        placeholder: &str,
        help: Option<&str>,
        validator: Option<TextValidator>,
    ) -> Result<String, Box<dyn std::error::Error>> {
        let mut prompt = inquire::Text::new(label).with_placeholder(placeholder);
        if let Some(h) = help {
            prompt = prompt.with_help_message(h);
        }
        if let Some(v) = validator {
            let v: SharedTextValidator = Arc::from(v);
            prompt = prompt.with_validator(move |input: &str| match v(input) {
                Ok(()) => Ok(inquire::validator::Validation::Valid),
                Err(msg) => Ok(inquire::validator::Validation::Invalid(msg.into())),
            });
        }
        Ok(prompt.prompt()?)
    }

    fn run_multi_select(
        &self,
        label: &str,
        options: &[&str],
        defaults: &[usize],
        help: Option<&str>,
        validator: Option<CountValidator>,
    ) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let mut prompt = inquire::MultiSelect::new(label, options.to_vec());
        prompt = prompt.with_default(defaults);
        if let Some(h) = help {
            prompt = prompt.with_help_message(h);
        }
        if let Some(v) = validator {
            let v: SharedCountValidator = Arc::from(v);
            prompt = prompt.with_validator(
                move |selected: &[inquire::list_option::ListOption<&&str>]| match v(selected.len())
                {
                    Ok(()) => Ok(inquire::validator::Validation::Valid),
                    Err(msg) => Ok(inquire::validator::Validation::Invalid(msg.into())),
                },
            );
        }
        let selected = prompt.prompt()?;
        Ok(selected.iter().map(|s| (*s).to_string()).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // All methods error at `.prompt()` without a TTY, but the branch logic
    // before that call is exercised, covering both Some/None arms.

    #[test]
    fn run_select_with_help_covers_some_branch() {
        let backend = InquireBackend;
        let result = backend.run_select("label", &["a", "b"], 0, Some("help"));
        assert!(result.is_err());
    }

    #[test]
    fn run_select_without_help_covers_none_branch() {
        let backend = InquireBackend;
        let result = backend.run_select("label", &["a", "b"], 0, None);
        assert!(result.is_err());
    }

    #[test]
    fn run_confirm_with_help_covers_some_branch() {
        let backend = InquireBackend;
        let result = backend.run_confirm("sure?", true, Some("help"));
        assert!(result.is_err());
    }

    #[test]
    fn run_confirm_without_help_covers_none_branch() {
        let backend = InquireBackend;
        let result = backend.run_confirm("sure?", true, None);
        assert!(result.is_err());
    }

    #[test]
    fn run_text_with_help_and_validator_covers_some_branches() {
        let backend = InquireBackend;
        let validator: TextValidator = Box::new(|_| Ok(()));
        let result = backend.run_text("name", "placeholder", Some("help"), Some(validator));
        assert!(result.is_err());
    }

    #[test]
    fn run_text_without_help_or_validator_covers_none_branches() {
        let backend = InquireBackend;
        let result = backend.run_text("name", "placeholder", None, None);
        assert!(result.is_err());
    }

    #[test]
    fn run_multi_select_with_help_and_validator_covers_some_branches() {
        let backend = InquireBackend;
        let validator: CountValidator = Box::new(|_| Ok(()));
        let result =
            backend.run_multi_select("pick", &["a", "b"], &[0], Some("help"), Some(validator));
        assert!(result.is_err());
    }

    #[test]
    fn run_multi_select_without_help_or_validator_covers_none_branches() {
        let backend = InquireBackend;
        let result = backend.run_multi_select("pick", &["a", "b"], &[0], None, None);
        assert!(result.is_err());
    }
}
