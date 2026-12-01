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
