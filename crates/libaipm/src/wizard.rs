//! Shared wizard types, theming, and prompt execution for interactive CLI prompts.
//!
//! Gated behind the `wizard` feature flag because it depends on `inquire`.
//! The `aipm` binary enables this feature for interactive wizard flows.

mod inquire_backend;

/// Describes a single prompt step in the wizard.
#[derive(Debug)]
pub struct PromptStep {
    /// Human-readable label shown to the user.
    pub label: &'static str,
    /// The kind of prompt.
    pub kind: PromptKind,
    /// Optional help message shown below the prompt.
    pub help: Option<&'static str>,
}

/// The kind of interactive prompt.
#[derive(Debug)]
pub enum PromptKind {
    /// Single-choice list.
    Select {
        /// Option labels.
        options: Vec<&'static str>,
        /// Index of the default selection.
        default_index: usize,
    },
    /// Yes/no confirmation.
    Confirm {
        /// Default value (true = yes).
        default: bool,
    },
    /// Free-form text input.
    Text {
        /// Grey placeholder text (shown when input is empty).
        placeholder: String,
        /// Whether to apply name validation to this input.
        validate: bool,
    },
    /// Multi-choice list (zero or more selections).
    MultiSelect {
        /// Option labels shown to the user.
        options: Vec<&'static str>,
        /// Per-option default selection state (`true` = pre-selected).
        defaults: Vec<bool>,
        /// Minimum required selections. `0` means no constraint;
        /// `1` rejects empty submissions with a validator message.
        min_selections: usize,
    },
}

/// Raw answer collected from a prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptAnswer {
    /// Index of the selected option.
    Selected(usize),
    /// Boolean confirmation.
    Bool(bool),
    /// Text input.
    Text(String),
    /// Indices of the selected options in a multi-select prompt.
    MultiSelected(Vec<usize>),
}

/// A boxed text-input validator: receives the input string, returns `Ok(())`
/// on success or `Err(message)` on failure.
type TextValidator = Box<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// A boxed selection-count validator: receives the number of selected items,
/// returns `Ok(())` on success or `Err(message)` on failure.
type CountValidator = Box<dyn Fn(usize) -> Result<(), String> + Send + Sync>;

/// Shared reference to a text-input validator.
type SharedTextValidator = std::sync::Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// Shared reference to a selection-count validator.
type SharedCountValidator = std::sync::Arc<dyn Fn(usize) -> Result<(), String> + Send + Sync>;

/// Build a styled `RenderConfig` for a modern prompt appearance.
pub fn styled_render_config() -> inquire::ui::RenderConfig<'static> {
    use inquire::ui::{Color, RenderConfig, StyleSheet, Styled};

    let mut config = RenderConfig::default_colored();
    config.prompt_prefix = Styled::new("?").with_fg(Color::LightCyan);
    config.answered_prompt_prefix = Styled::new("\u{2713}").with_fg(Color::LightGreen);
    config.placeholder = StyleSheet::new().with_fg(Color::DarkGrey);
    config
}

/// Abstraction over the raw prompt interaction, enabling testability.
pub(crate) trait PromptBackend {
    /// Run a single-choice select prompt, returning the chosen option string.
    fn run_select(
        &self,
        label: &str,
        options: &[&str],
        default_index: usize,
        help: Option<&str>,
    ) -> Result<String, Box<dyn std::error::Error>>;

    /// Run a yes/no confirmation prompt.
    fn run_confirm(
        &self,
        label: &str,
        default: bool,
        help: Option<&str>,
    ) -> Result<bool, Box<dyn std::error::Error>>;

    /// Run a text input prompt with an optional validator.
    fn run_text(
        &self,
        label: &str,
        placeholder: &str,
        help: Option<&str>,
        validator: Option<TextValidator>,
    ) -> Result<String, Box<dyn std::error::Error>>;

    /// Run a multi-select prompt with optional minimum-selection validation.
    fn run_multi_select(
        &self,
        label: &str,
        options: &[&str],
        defaults: &[usize],
        help: Option<&str>,
        validator: Option<CountValidator>,
    ) -> Result<Vec<String>, Box<dyn std::error::Error>>;
}

/// Execute a sequence of prompt steps against a real terminal via `inquire`.
///
/// Each [`PromptStep`] is dispatched to the corresponding `inquire` prompt type.
/// Text prompts with `validate: true` use
/// [`crate::manifest::validate::check_name()`] in `Interactive` mode.
/// Returns one [`PromptAnswer`] per step, in order.
pub fn execute_prompts(
    steps: &[PromptStep],
) -> Result<Vec<PromptAnswer>, Box<dyn std::error::Error>> {
    execute_prompts_with(steps, &inquire_backend::InquireBackend)
}

/// Core prompt-execution loop, parameterised over a [`PromptBackend`].
pub(crate) fn execute_prompts_with(
    steps: &[PromptStep],
    backend: &dyn PromptBackend,
) -> Result<Vec<PromptAnswer>, Box<dyn std::error::Error>> {
    let mut answers = Vec::with_capacity(steps.len());

    for step in steps {
        let answer = match &step.kind {
            PromptKind::Select { options, default_index } => {
                let choice = backend.run_select(step.label, options, *default_index, step.help)?;
                let index =
                    options.iter().position(|o| *o == choice.as_str()).ok_or_else(|| {
                        format!(
                            "internal error: selected choice `{choice}` \
                             not found in options for prompt `{}`",
                            step.label
                        )
                    })?;
                PromptAnswer::Selected(index)
            },
            PromptKind::Confirm { default } => {
                let result = backend.run_confirm(step.label, *default, step.help)?;
                PromptAnswer::Bool(result)
            },
            PromptKind::Text { placeholder, validate } => {
                let validator: Option<TextValidator> = if *validate {
                    Some(Box::new(|input: &str| {
                        crate::manifest::validate::check_name(
                            input,
                            crate::manifest::validate::ValidationMode::Interactive,
                        )
                    }))
                } else {
                    None
                };
                let result = backend.run_text(step.label, placeholder, step.help, validator)?;
                PromptAnswer::Text(result)
            },
            PromptKind::MultiSelect { options, defaults, min_selections } => {
                let default_indices: Vec<usize> = defaults
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &d)| if d { Some(i) } else { None })
                    .collect();
                let validator: Option<CountValidator> = if *min_selections > 0 {
                    let min = *min_selections;
                    Some(Box::new(move |count: usize| {
                        if count < min {
                            Err(format!(
                                "Select at least {min} option{}",
                                if min == 1 { "" } else { "s" }
                            ))
                        } else {
                            Ok(())
                        }
                    }))
                } else {
                    None
                };
                let selected = backend.run_multi_select(
                    step.label,
                    options,
                    &default_indices,
                    step.help,
                    validator,
                )?;
                let indices: Vec<usize> = selected
                    .iter()
                    .filter_map(|s| options.iter().position(|o| *o == s.as_str()))
                    .collect();
                PromptAnswer::MultiSelected(indices)
            },
        };
        answers.push(answer);
    }

    Ok(answers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct MockBackend {
        select_answers: RefCell<Vec<String>>,
        confirm_answers: RefCell<Vec<bool>>,
        text_answers: RefCell<Vec<String>>,
        multi_select_answers: RefCell<Vec<Vec<String>>>,
        call_validators: bool,
    }

    impl MockBackend {
        fn with_select(answer: &str) -> Self {
            Self {
                select_answers: RefCell::new(vec![answer.to_string()]),
                confirm_answers: RefCell::new(Vec::new()),
                text_answers: RefCell::new(Vec::new()),
                multi_select_answers: RefCell::new(Vec::new()),
                call_validators: false,
            }
        }

        fn with_confirm(answer: bool) -> Self {
            Self {
                select_answers: RefCell::new(Vec::new()),
                confirm_answers: RefCell::new(vec![answer]),
                text_answers: RefCell::new(Vec::new()),
                multi_select_answers: RefCell::new(Vec::new()),
                call_validators: false,
            }
        }

        fn with_text(answer: &str, call_validators: bool) -> Self {
            Self {
                select_answers: RefCell::new(Vec::new()),
                confirm_answers: RefCell::new(Vec::new()),
                text_answers: RefCell::new(vec![answer.to_string()]),
                multi_select_answers: RefCell::new(Vec::new()),
                call_validators,
            }
        }

        fn with_multi_select(answers: Vec<String>, call_validators: bool) -> Self {
            Self {
                select_answers: RefCell::new(Vec::new()),
                confirm_answers: RefCell::new(Vec::new()),
                text_answers: RefCell::new(Vec::new()),
                multi_select_answers: RefCell::new(vec![answers]),
                call_validators,
            }
        }
    }

    impl PromptBackend for MockBackend {
        fn run_select(
            &self,
            _label: &str,
            _options: &[&str],
            _default_index: usize,
            _help: Option<&str>,
        ) -> Result<String, Box<dyn std::error::Error>> {
            self.select_answers.borrow_mut().pop().ok_or_else(|| "no select answer queued".into())
        }

        fn run_confirm(
            &self,
            _label: &str,
            _default: bool,
            _help: Option<&str>,
        ) -> Result<bool, Box<dyn std::error::Error>> {
            self.confirm_answers.borrow_mut().pop().ok_or_else(|| "no confirm answer queued".into())
        }

        fn run_text(
            &self,
            _label: &str,
            _placeholder: &str,
            _help: Option<&str>,
            validator: Option<TextValidator>,
        ) -> Result<String, Box<dyn std::error::Error>> {
            let answer: String =
                self.text_answers.borrow_mut().pop().ok_or_else(
                    || -> Box<dyn std::error::Error> { "no text answer queued".into() },
                )?;
            if self.call_validators {
                if let Some(v) = validator {
                    v(&answer).map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
                }
            }
            Ok(answer)
        }

        fn run_multi_select(
            &self,
            _label: &str,
            _options: &[&str],
            _defaults: &[usize],
            _help: Option<&str>,
            validator: Option<CountValidator>,
        ) -> Result<Vec<String>, Box<dyn std::error::Error>> {
            let answer = self.multi_select_answers.borrow_mut().pop().ok_or_else(
                || -> Box<dyn std::error::Error> { "no multi_select answer queued".into() },
            )?;
            if self.call_validators {
                if let Some(v) = validator {
                    v(answer.len()).map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
                }
            }
            Ok(answer)
        }
    }

    #[test]
    fn prompt_step_debug_format() {
        let step = PromptStep {
            label: "test",
            kind: PromptKind::Text { placeholder: "ph".to_string(), validate: false },
            help: Some("help text"),
        };
        let debug = format!("{step:?}");
        assert!(debug.contains("test"));
    }

    #[test]
    fn prompt_kind_variants() {
        let select = PromptKind::Select { options: vec!["a"], default_index: 0 };
        let confirm = PromptKind::Confirm { default: true };
        let text = PromptKind::Text { placeholder: String::new(), validate: false };
        let multi = PromptKind::MultiSelect {
            options: vec!["x", "y"],
            defaults: vec![true, false],
            min_selections: 0,
        };
        assert!(format!("{select:?}").contains("Select"));
        assert!(format!("{confirm:?}").contains("Confirm"));
        assert!(format!("{text:?}").contains("Text"));
        assert!(format!("{multi:?}").contains("MultiSelect"));
    }

    #[test]
    fn prompt_answer_equality() {
        assert_eq!(PromptAnswer::Selected(0), PromptAnswer::Selected(0));
        assert_eq!(PromptAnswer::Bool(true), PromptAnswer::Bool(true));
        assert_eq!(PromptAnswer::Text("a".into()), PromptAnswer::Text("a".into()));
        assert_ne!(PromptAnswer::Selected(0), PromptAnswer::Selected(1));
        assert_eq!(
            PromptAnswer::MultiSelected(vec![0, 2]),
            PromptAnswer::MultiSelected(vec![0, 2])
        );
        assert_ne!(PromptAnswer::MultiSelected(vec![0]), PromptAnswer::MultiSelected(vec![1]));
    }

    #[test]
    fn styled_render_config_returns_config() {
        let config = styled_render_config();
        let _ = format!("{:?}", config.prompt_prefix);
    }

    #[test]
    fn execute_prompts_empty_steps_returns_empty_vec() {
        let result = execute_prompts(&[]);
        assert!(result.is_ok());
        let answers = result.unwrap_or_default();
        assert!(answers.is_empty());
    }

    #[test]
    fn select_prompt_finds_matching_index() {
        let backend = MockBackend::with_select("b");
        let steps = [PromptStep {
            label: "Pick one",
            kind: PromptKind::Select { options: vec!["a", "b", "c"], default_index: 0 },
            help: Some("choose wisely"),
        }];
        let answers = execute_prompts_with(&steps, &backend).unwrap_or_default();
        assert_eq!(answers, vec![PromptAnswer::Selected(1)]);
    }

    #[test]
    fn select_prompt_errors_on_unknown_choice() {
        let backend = MockBackend::with_select("missing");
        let steps = [PromptStep {
            label: "Pick",
            kind: PromptKind::Select { options: vec!["a", "b"], default_index: 0 },
            help: None,
        }];
        let err = execute_prompts_with(&steps, &backend).unwrap_err();
        assert!(err.to_string().contains("not found in options"));
    }

    #[test]
    fn confirm_prompt_returns_bool() {
        let backend = MockBackend::with_confirm(true);
        let steps = [PromptStep {
            label: "Sure?",
            kind: PromptKind::Confirm { default: false },
            help: None,
        }];
        let answers = execute_prompts_with(&steps, &backend).unwrap_or_default();
        assert_eq!(answers, vec![PromptAnswer::Bool(true)]);
    }

    #[test]
    fn text_prompt_without_validation() {
        let backend = MockBackend::with_text("hello", false);
        let steps = [PromptStep {
            label: "Name",
            kind: PromptKind::Text { placeholder: "ph".into(), validate: false },
            help: None,
        }];
        let answers = execute_prompts_with(&steps, &backend).unwrap_or_default();
        assert_eq!(answers, vec![PromptAnswer::Text("hello".into())]);
    }

    #[test]
    fn text_prompt_with_valid_name() {
        let backend = MockBackend::with_text("valid-name", true);
        let steps = [PromptStep {
            label: "Name",
            kind: PromptKind::Text { placeholder: "ph".into(), validate: true },
            help: Some("enter a name"),
        }];
        let answers = execute_prompts_with(&steps, &backend).unwrap_or_default();
        assert_eq!(answers, vec![PromptAnswer::Text("valid-name".into())]);
    }

    #[test]
    fn text_prompt_with_invalid_name_errors() {
        let backend = MockBackend::with_text("INVALID!!!", true);
        let steps = [PromptStep {
            label: "Name",
            kind: PromptKind::Text { placeholder: "ph".into(), validate: true },
            help: None,
        }];
        assert!(execute_prompts_with(&steps, &backend).is_err());
    }

    #[test]
    fn multi_select_without_min_constraint() {
        let backend = MockBackend::with_multi_select(vec!["x".into()], false);
        let steps = [PromptStep {
            label: "Features",
            kind: PromptKind::MultiSelect {
                options: vec!["x", "y", "z"],
                defaults: vec![true, false, true],
                min_selections: 0,
            },
            help: None,
        }];
        let answers = execute_prompts_with(&steps, &backend).unwrap_or_default();
        assert_eq!(answers, vec![PromptAnswer::MultiSelected(vec![0])]);
    }

    #[test]
    fn multi_select_with_min_satisfied() {
        let backend = MockBackend::with_multi_select(vec!["a".into(), "b".into()], true);
        let steps = [PromptStep {
            label: "Pick",
            kind: PromptKind::MultiSelect {
                options: vec!["a", "b", "c"],
                defaults: vec![false, false, false],
                min_selections: 1,
            },
            help: Some("pick some"),
        }];
        let answers = execute_prompts_with(&steps, &backend).unwrap_or_default();
        assert_eq!(answers, vec![PromptAnswer::MultiSelected(vec![0, 1])]);
    }

    #[test]
    fn multi_select_min_one_rejects_empty() {
        let backend = MockBackend::with_multi_select(vec![], true);
        let steps = [PromptStep {
            label: "Pick",
            kind: PromptKind::MultiSelect {
                options: vec!["a", "b"],
                defaults: vec![false, false],
                min_selections: 1,
            },
            help: None,
        }];
        let err = execute_prompts_with(&steps, &backend).unwrap_err();
        assert!(err.to_string().contains("Select at least 1 option"));
    }

    #[test]
    fn multi_select_min_plural_rejects_too_few() {
        let backend = MockBackend::with_multi_select(vec!["a".into()], true);
        let steps = [PromptStep {
            label: "Pick",
            kind: PromptKind::MultiSelect {
                options: vec!["a", "b", "c"],
                defaults: vec![false, false, false],
                min_selections: 2,
            },
            help: None,
        }];
        let err = execute_prompts_with(&steps, &backend).unwrap_err();
        assert!(err.to_string().contains("Select at least 2 options"));
    }

    #[test]
    fn multi_select_unrecognised_option_excluded() {
        let backend = MockBackend::with_multi_select(vec!["a".into(), "unknown".into()], false);
        let steps = [PromptStep {
            label: "Pick",
            kind: PromptKind::MultiSelect {
                options: vec!["a", "b"],
                defaults: vec![false, false],
                min_selections: 0,
            },
            help: None,
        }];
        let answers = execute_prompts_with(&steps, &backend).unwrap_or_default();
        assert_eq!(answers, vec![PromptAnswer::MultiSelected(vec![0])]);
    }

    #[test]
    fn text_prompt_no_validator_with_validators_enabled() {
        let backend = MockBackend::with_text("anything", true);
        let steps = [PromptStep {
            label: "Name",
            kind: PromptKind::Text { placeholder: "ph".into(), validate: false },
            help: None,
        }];
        let answers = execute_prompts_with(&steps, &backend).unwrap_or_default();
        assert_eq!(answers, vec![PromptAnswer::Text("anything".into())]);
    }

    #[test]
    fn multi_select_no_validator_with_validators_enabled() {
        let backend = MockBackend::with_multi_select(vec!["a".into()], true);
        let steps = [PromptStep {
            label: "Pick",
            kind: PromptKind::MultiSelect {
                options: vec!["a", "b"],
                defaults: vec![false, false],
                min_selections: 0,
            },
            help: None,
        }];
        let answers = execute_prompts_with(&steps, &backend).unwrap_or_default();
        assert_eq!(answers, vec![PromptAnswer::MultiSelected(vec![0])]);
    }
}
