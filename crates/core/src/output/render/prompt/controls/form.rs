//! Declarative multi-step [`Form`] runner supporting conditional steps,
//! progress counters, and `Shift+Tab` back navigation.

use std::fmt;
use std::io::{Read, Write};

use super::super::error::PromptError;
use super::super::session::PromptSession;
use super::super::widget::{NavigationMode, StepOutcome, Widget};

/// Navigation directive returned by a custom form step.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum StepNav {
    /// Advance to the next enabled step.
    Next,
    /// Return to the nearest preceding enabled step.
    Back,
    /// Abort the entire form with [`PromptError::Cancelled`].
    Cancel,
}

/// Metadata supplied to each form step when it runs.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct StepMeta {
    index: usize,
    total: usize,
    navigation: NavigationMode,
}

impl StepMeta {
    /// 1-based position of this step among currently enabled steps.
    #[must_use]
    pub const fn index(self) -> usize {
        self.index
    }

    /// Total count of currently enabled steps.
    #[must_use]
    pub const fn total(self) -> usize {
        self.total
    }

    /// Navigation mode for this step (`AllowBack` when an earlier enabled step
    /// exists).
    #[must_use]
    pub const fn navigation(self) -> NavigationMode {
        self.navigation
    }

    /// Whether an earlier enabled step exists for `Shift+Tab` back navigation.
    #[must_use]
    pub fn allow_back(self) -> bool {
        self.navigation == NavigationMode::AllowBack
    }

    /// `(index, total)` pair formatted for
    /// [`PromptSession::ask_step`].
    #[must_use]
    pub const fn progress(self) -> (usize, usize) {
        (self.index, self.total)
    }
}

type StepPredicate<S> = Box<dyn Fn(&S) -> bool>;
type StepRunner<S, R, W> =
    Box<dyn FnMut(&mut S, &mut PromptSession<R, W>, StepMeta) -> Result<StepNav, PromptError>>;

struct FormStep<S, R, W> {
    when: Option<StepPredicate<S>>,
    run: StepRunner<S, R, W>,
}

/// Ordered multi-step prompt form mutating caller-owned state `S`.
///
/// Steps registered with [`Self::ask_step`] or [`Self::ask_step_when`]
/// automatically display `(step/total)` progress, skip disabled predicates in
/// both directions, and re-open prior steps on `Shift+Tab`.
pub struct Form<S, R, W> {
    state: S,
    steps: Vec<FormStep<S, R, W>>,
}

impl<S, R: Read, W: Write> Form<S, R, W> {
    /// Start a form carrying initial `state`.
    #[must_use]
    pub const fn new(state: S) -> Self {
        Self {
            state,
            steps: Vec::new(),
        }
    }

    /// Append a custom step that always runs.
    #[must_use]
    pub fn step<F>(mut self, run: F) -> Self
    where
        F: FnMut(&mut S, &mut PromptSession<R, W>, StepMeta) -> Result<StepNav, PromptError>
            + 'static,
    {
        self.steps.push(FormStep {
            when: None,
            run: Box::new(run),
        });
        self
    }

    /// Append a custom step that runs only when `predicate(&state)` returns
    /// `true`.
    #[must_use]
    pub fn step_when<P, F>(mut self, predicate: P, run: F) -> Self
    where
        P: Fn(&S) -> bool + 'static,
        F: FnMut(&mut S, &mut PromptSession<R, W>, StepMeta) -> Result<StepNav, PromptError>
            + 'static,
    {
        self.steps.push(FormStep {
            when: Some(Box::new(predicate)),
            run: Box::new(run),
        });
        self
    }

    /// Append a [`Widget`] step that builds a widget from `&S` and applies its
    /// submitted value back into `&mut S`.
    #[must_use]
    pub fn ask_step<Wdg, B, A>(self, build: B, apply: A) -> Self
    where
        Wdg: Widget,
        B: Fn(&S) -> Wdg + 'static,
        A: Fn(&mut S, Wdg::Output) + 'static,
    {
        self.step(move |state, session, meta| run_widget_step(state, session, meta, &build, &apply))
    }

    /// Append a conditional [`Widget`] step that runs only when
    /// `predicate(&state)` returns `true`.
    #[must_use]
    pub fn ask_step_when<Wdg, P, B, A>(self, predicate: P, build: B, apply: A) -> Self
    where
        Wdg: Widget,
        P: Fn(&S) -> bool + 'static,
        B: Fn(&S) -> Wdg + 'static,
        A: Fn(&mut S, Wdg::Output) + 'static,
    {
        self.step_when(predicate, move |state, session, meta| {
            run_widget_step(state, session, meta, &build, &apply)
        })
    }

    /// Execute the form against `session` until the final enabled step submits
    /// or the operator cancels.
    ///
    /// # Errors
    ///
    /// Returns [`PromptError::Cancelled`] on cancellation, or any widget or
    /// terminal I/O error raised by a step.
    pub fn run(mut self, session: &mut PromptSession<R, W>) -> Result<S, PromptError> {
        let mut cursor = 0usize;
        while cursor < self.steps.len() {
            let active_indices: Vec<usize> = self
                .steps
                .iter()
                .enumerate()
                .filter_map(|(idx, step)| {
                    let enabled = step.when.as_ref().is_none_or(|pred| pred(&self.state));
                    enabled.then_some(idx)
                })
                .collect();

            let Some(pos) = active_indices.iter().position(|&idx| idx >= cursor) else {
                break;
            };
            let Some(&current_idx) = active_indices.get(pos) else {
                break;
            };
            let meta = StepMeta {
                index: pos.saturating_add(1),
                total: active_indices.len(),
                navigation: if pos > 0 {
                    NavigationMode::AllowBack
                } else {
                    NavigationMode::ForwardOnly
                },
            };

            let Some(step) = self.steps.get_mut(current_idx) else {
                break;
            };
            let nav = (step.run)(&mut self.state, session, meta)?;
            match nav {
                StepNav::Next => {
                    cursor = current_idx.saturating_add(1);
                }
                StepNav::Back => {
                    cursor = pos
                        .checked_sub(1)
                        .and_then(|prev_pos| active_indices.get(prev_pos))
                        .copied()
                        .unwrap_or(current_idx);
                }
                StepNav::Cancel => return Err(PromptError::Cancelled),
            }
        }
        Ok(self.state)
    }
}

impl<S: fmt::Debug, R, W> fmt::Debug for Form<S, R, W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Form")
            .field("state", &self.state)
            .field("step_count", &self.steps.len())
            .finish()
    }
}

fn run_widget_step<S, R: Read, W: Write, Wdg: Widget>(
    state: &mut S,
    session: &mut PromptSession<R, W>,
    meta: StepMeta,
    build: &impl Fn(&S) -> Wdg,
    apply: &impl Fn(&mut S, Wdg::Output),
) -> Result<StepNav, PromptError> {
    let mut widget = build(state);
    match session.ask_step(&mut widget, meta.navigation(), Some(meta.progress()))? {
        StepOutcome::Submitted(value) => {
            apply(state, value);
            Ok(StepNav::Next)
        }
        StepOutcome::Back => Ok(StepNav::Back),
        StepOutcome::Cancelled => Ok(StepNav::Cancel),
    }
}
