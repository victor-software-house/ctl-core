//! The JSON envelope types. A view serializes a result as is. The envelope
//! wraps a success or a failure for a reader that wants a status and a schema
//! version: [`Envelope::Ok`] holds a result, and [`Envelope::Err`] holds an
//! [`ErrorBody`].
//!
//! `View::emit_err` writes an `Envelope::Err` for a failure with no model.
//! A JSON failure goes to stderr, and stdout stays empty. The types serialize
//! with the `json` feature and describe themselves with `schema`.
//!
//! ```
//! use ctl_core::model::{Envelope, ErrorBody, SCHEMA_VERSION};
//!
//! let failed = Envelope::<()>::err(ErrorBody::new("toy", "no such row"));
//! assert!(matches!(
//!     failed,
//!     Envelope::Err {
//!         schema_version: SCHEMA_VERSION,
//!         ..
//!     }
//! ));
//! ```

/// The envelope shape version, written to every envelope as `schema_version`.
/// ctl-core raises it when the envelope shape changes.
pub const SCHEMA_VERSION: u32 = 1;

/// Hosts `JsonSchema`.
mod wire {

    /// A JSON envelope: `status` is `ok` with `data`, or `err` with `error`,
    /// and both carry `schema_version`.
    ///
    /// Build one with [`Envelope::ok`] or [`Envelope::err`]. Each variant can
    /// gain a field in a minor release, so a pattern outside ctl-core ends
    /// with `..`.
    #[expect(
        clippy::large_enum_variant,
        reason = "a failure builds one envelope, and boxing `error` would change a public field"
    )]
    #[derive(Clone, Debug, Eq, PartialEq)]
    #[cfg_attr(feature = "json", derive(serde::Deserialize, serde::Serialize))]
    #[cfg_attr(feature = "json", serde(tag = "status", rename_all = "snake_case"))]
    #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
    pub enum Envelope<T> {
        /// A success. Serializes with `"status": "ok"`.
        #[non_exhaustive]
        Ok {
            /// The envelope shape version,
            /// [`SCHEMA_VERSION`](super::SCHEMA_VERSION).
            schema_version: u32,
            /// The command's result.
            #[cfg_attr(feature = "json", serde(rename = "data"))]
            payload: T,
        },
        /// A failure. Serializes with `"status": "err"`.
        #[non_exhaustive]
        Err {
            /// The envelope shape version,
            /// [`SCHEMA_VERSION`](super::SCHEMA_VERSION).
            schema_version: u32,
            /// What failed.
            error: ErrorBody,
        },
    }

    /// The payload of a failure envelope: which binary failed, why, and a word
    /// that names the failure when the CLI gives one.
    ///
    /// Each part of a failure has a field of its own, and JSON leaves out a
    /// field that is empty. `message` is one sentence. The causes of a handler
    /// error, the problems of a refused input, the usage line of a parse error,
    /// and clap's parts of that error go in `causes`, `problems`, `usage`, and
    /// `parse`.
    ///
    /// Build one with [`ErrorBody::new`], and add the rest with its builders,
    /// such as [`ErrorBody::code`] and [`ErrorBody::causes`]. A field can join
    /// it in a minor release, so a struct literal outside ctl-core does not
    /// compile.
    #[derive(Clone, Debug, Eq, PartialEq)]
    #[non_exhaustive]
    #[cfg_attr(feature = "json", derive(serde::Deserialize, serde::Serialize))]
    #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
    pub struct ErrorBody {
        /// The name of the binary that failed, such as `toy`.
        pub bin: String,
        /// What failed, in one sentence. It never holds a part that has a
        /// field of its own: the further causes of an `anyhow` error are in
        /// `causes`, and the problems of an input in `problems`.
        pub message: String,
        /// A word a script can match on, such as `not_found`, which stays
        /// the same when the message is reworded. The CLI names its values.
        /// Serializes as `kind`; JSON leaves the field out when it is `None`,
        /// and the schema does not require it.
        #[cfg_attr(
            feature = "json",
            serde(rename = "kind", default, skip_serializing_if = "Option::is_none")
        )]
        pub code: Option<String>,
        /// Each further error of an `anyhow` chain after `message`, outermost
        /// first. JSON leaves the field out when it is empty.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        pub causes: Vec<String>,
        /// The problems of a refused input, one per problem, in the order
        /// found. JSON leaves the field out when it is empty.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        pub problems: Vec<InputProblem>,
        /// The usage line of the command a parse error selected, without the
        /// `Usage:` label and with no styling, such as
        /// `toy show [OPTIONS] <ID>`. JSON leaves the field out when it is
        /// `None`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        pub usage: Option<String>,
        /// The parts of a parse error. JSON leaves the field out when it is
        /// `None`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        pub parse: Option<ParseFailure>,
        /// What a person reads in the non-JSON error: the text the failure
        /// printed before it had fields, such as clap's whole message with its
        /// tips and usage, or an `anyhow` chain joined with `: `. JSON carries
        /// the parts in their own fields, so this stays out of JSON and out of
        /// the schema. `None` prints `message`.
        #[cfg_attr(feature = "json", serde(skip))]
        #[cfg_attr(feature = "schema", schemars(skip))]
        pub(super) text: Option<String>,
    }

    /// One problem of a refused input, placed on its line when the text allows
    /// it.
    ///
    /// Build one with [`InputProblem::new`] and place it with its builders. A
    /// field can join it in a minor release.
    #[derive(Clone, Debug, Eq, PartialEq)]
    #[non_exhaustive]
    #[cfg_attr(feature = "json", derive(serde::Deserialize, serde::Serialize))]
    #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
    pub struct InputProblem {
        /// The input's name, usually its path.
        pub input: String,
        /// The 1-based line. JSON leaves the field out when it is `None`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        pub line: Option<usize>,
        /// The 1-based column. JSON leaves the field out when it is `None`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        pub column: Option<usize>,
        /// The field it concerns, such as `packages[1].name`. JSON leaves the
        /// field out when it is `None`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        pub field: Option<String>,
        /// What a person changes to fix it.
        pub message: String,
    }

    /// The parts of a parse error, one field per kind of context clap gives.
    ///
    /// `reason` is always there. The rest come from clap's error context, so a
    /// build without ctl-core's `error-context` feature leaves them empty,
    /// and JSON leaves each empty field out. Build one with
    /// [`ParseFailure::new`] and add the parts with its builders. A field can
    /// join it in a minor release.
    #[derive(Clone, Debug, Eq, PartialEq)]
    #[non_exhaustive]
    #[cfg_attr(feature = "json", derive(serde::Deserialize, serde::Serialize))]
    #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
    pub struct ParseFailure {
        /// Clap's error kind in snake case, such as `unknown_argument`.
        pub reason: String,
        /// The argument the error is about, such as `--bogus`: clap's
        /// `InvalidArg`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        pub argument: Option<String>,
        /// The required arguments the command line left out, such as `<TO>`:
        /// clap's `InvalidArg` of a missing required argument.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        pub missing: Vec<String>,
        /// The value clap refused: `InvalidValue`. Serializes as `value`.
        #[cfg_attr(
            feature = "json",
            serde(rename = "value", default, skip_serializing_if = "Option::is_none")
        )]
        pub rejected: Option<String>,
        /// The values the argument accepts: `ValidValue`. Serializes as
        /// `valid_values`.
        #[cfg_attr(
            feature = "json",
            serde(
                rename = "valid_values",
                default,
                skip_serializing_if = "Vec::is_empty"
            )
        )]
        pub allowed: Vec<String>,
        /// The subcommand the error is about: the one clap refused, or the
        /// command that needs a subcommand it was not given. Clap's
        /// `InvalidSubcommand`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        pub subcommand: Option<String>,
        /// The subcommands the command accepts: `ValidSubcommand`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        pub valid_subcommands: Vec<String>,
        /// The arguments clap found close to the one given: `SuggestedArg`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        pub suggested_arguments: Vec<String>,
        /// The values clap found close to the one given: `SuggestedValue`.
        /// Serializes as `suggested_values`.
        #[cfg_attr(
            feature = "json",
            serde(
                rename = "suggested_values",
                default,
                skip_serializing_if = "Vec::is_empty"
            )
        )]
        pub suggested_inputs: Vec<String>,
        /// The subcommands clap found close to the one given:
        /// `SuggestedSubcommand`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        pub suggested_subcommands: Vec<String>,
        /// The commands clap suggests instead: `SuggestedCommand`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        pub suggested_commands: Vec<String>,
        /// The arguments the argument cannot be used with: `PriorArg`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        pub conflicts_with: Vec<String>,
        /// How many values the argument got: `ActualNumValues`. Serializes as
        /// `actual_values`.
        #[cfg_attr(
            feature = "json",
            serde(
                rename = "actual_values",
                default,
                skip_serializing_if = "Option::is_none"
            )
        )]
        pub received_count: Option<usize>,
        /// How many values the argument takes: `ExpectedNumValues`. Serializes
        /// as `expected_values`.
        #[cfg_attr(
            feature = "json",
            serde(
                rename = "expected_values",
                default,
                skip_serializing_if = "Option::is_none"
            )
        )]
        pub expected_count: Option<usize>,
        /// The fewest values the argument takes: `MinValues`. Serializes as
        /// `min_values`.
        #[cfg_attr(
            feature = "json",
            serde(
                rename = "min_values",
                default,
                skip_serializing_if = "Option::is_none"
            )
        )]
        pub min_count: Option<usize>,
        /// The argument that follows `--`: `TrailingArg`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        pub trailing_argument: Option<String>,
        /// Clap's tips, such as how to pass a value that looks like a flag:
        /// `Suggested`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        pub tips: Vec<String>,
        /// Messages a CLI's own code attached to the error: `Custom`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        pub notes: Vec<String>,
        /// Concrete suggestions for a missing required argument, each pairing
        /// a value with the command line to run.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        pub suggestions: Vec<Suggestion>,
    }

    /// One concrete suggestion for a missing required argument, pairing a
    /// candidate value with a ready-to-run command line.
    ///
    /// Build one with [`Suggestion::new`] and add context with
    /// [`Suggestion::label`] and [`Suggestion::note`]. A field can join it in
    /// a minor release.
    #[derive(Clone, Debug, Eq, PartialEq)]
    #[non_exhaustive]
    #[cfg_attr(feature = "json", derive(serde::Deserialize, serde::Serialize))]
    #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
    pub struct Suggestion {
        /// The suggested argument value, such as `zsh`. Serializes as `value`.
        #[cfg_attr(feature = "json", serde(rename = "value"))]
        pub candidate: String,
        /// A ready-to-run command line incorporating `candidate`, such as
        /// `toy completion zsh`.
        pub command: String,
        /// Short reason why this value was suggested, such as `running shell`
        /// or `login shell`. JSON leaves the field out when it is `None`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        pub label: Option<String>,
        /// Optional follow-up guidance for the user. JSON leaves the field out
        /// when it is `None`.
        #[cfg_attr(
            feature = "json",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        pub note: Option<String>,
    }
}

pub use wire::{Envelope, ErrorBody, InputProblem, ParseFailure, Suggestion};

impl<T> Envelope<T> {
    /// Wrap `payload` in a current-version success envelope.
    #[must_use]
    pub fn ok(payload: T) -> Self {
        Self::Ok {
            schema_version: SCHEMA_VERSION,
            payload,
        }
    }

    /// Wrap `error` in a current-version failure envelope.
    #[must_use]
    pub fn err(error: ErrorBody) -> Self {
        Self::Err {
            schema_version: SCHEMA_VERSION,
            error,
        }
    }
}

impl ErrorBody {
    /// Build an error body from the failing binary's name and a message, with
    /// no `code`.
    #[must_use]
    pub fn new(bin: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            bin: bin.into(),
            message: message.into(),
            code: None,
            causes: Vec::new(),
            problems: Vec::new(),
            usage: None,
            parse: None,
            text: None,
        }
    }

    /// Set `code` (serialized as `kind`), the word that names the failure,
    /// such as `not_found`.
    #[must_use]
    pub fn code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    /// Set `causes`, each further error after `message`, outermost first.
    #[must_use]
    pub fn causes(mut self, causes: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.causes = causes.into_iter().map(Into::into).collect();
        self
    }

    /// Set `problems`, the problems of a refused input in the order found.
    #[must_use]
    pub fn problems(mut self, problems: impl IntoIterator<Item = InputProblem>) -> Self {
        self.problems = problems.into_iter().collect();
        self
    }

    /// Set `usage`, the usage line without its `Usage:` label.
    #[must_use]
    pub fn usage(mut self, usage: impl Into<String>) -> Self {
        self.usage = Some(usage.into());
        self
    }

    /// Set `parse`, the parts of a parse error.
    #[must_use]
    pub fn parse(mut self, parse: ParseFailure) -> Self {
        self.parse = Some(parse);
        self
    }

    /// Set the text a person reads, which `pretty` and the other
    /// non-JSON formats write after `{bin}: ` in place of `message`.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// The text a person reads, when the failure has one that `message`
    /// does not give: what it printed before `message` was one sentence.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }
}

impl InputProblem {
    /// Build a problem of the input `input` from its message, placed on no
    /// line and no field.
    #[must_use]
    pub fn new(input: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            input: input.into(),
            line: None,
            column: None,
            field: None,
            message: message.into(),
        }
    }

    /// Set `line`, 1-based.
    #[must_use]
    pub const fn line(mut self, line: usize) -> Self {
        self.line = Some(line);
        self
    }

    /// Set `column`, 1-based.
    #[must_use]
    pub const fn column(mut self, column: usize) -> Self {
        self.column = Some(column);
        self
    }

    /// Set `field`, the field the problem concerns.
    #[must_use]
    pub fn field(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }
}

impl ParseFailure {
    /// Build the parts of a parse error from its `reason`, with no other
    /// part.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            argument: None,
            missing: Vec::new(),
            rejected: None,
            allowed: Vec::new(),
            subcommand: None,
            valid_subcommands: Vec::new(),
            suggested_arguments: Vec::new(),
            suggested_inputs: Vec::new(),
            suggested_subcommands: Vec::new(),
            suggested_commands: Vec::new(),
            conflicts_with: Vec::new(),
            received_count: None,
            expected_count: None,
            min_count: None,
            trailing_argument: None,
            tips: Vec::new(),
            notes: Vec::new(),
            suggestions: Vec::new(),
        }
    }

    /// Set `argument`, the argument the error is about, such as `--bogus`:
    /// clap's `InvalidArg`.
    #[must_use]
    pub fn argument(mut self, argument: impl Into<String>) -> Self {
        self.argument = Some(argument.into());
        self
    }

    /// Set `missing`, the required arguments the command line left out, such as
    /// `<TO>`: clap's `InvalidArg` of a missing required argument.
    #[must_use]
    pub fn missing(mut self, missing: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.missing = missing.into_iter().map(Into::into).collect();
        self
    }

    /// Set `rejected` (serialized as `value`), the value clap refused:
    /// `InvalidValue`.
    #[must_use]
    pub fn rejected(mut self, rejected: impl Into<String>) -> Self {
        self.rejected = Some(rejected.into());
        self
    }

    /// Set `allowed` (serialized as `valid_values`), the values the argument
    /// accepts: `ValidValue`.
    #[must_use]
    pub fn allowed(mut self, allowed: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.allowed = allowed.into_iter().map(Into::into).collect();
        self
    }

    /// Set `subcommand`, the subcommand the error is about: the one clap
    /// refused, or the command that needs a subcommand it was not given. Clap's
    /// `InvalidSubcommand`.
    #[must_use]
    pub fn subcommand(mut self, subcommand: impl Into<String>) -> Self {
        self.subcommand = Some(subcommand.into());
        self
    }

    /// Set `valid_subcommands`, the subcommands the command accepts:
    /// `ValidSubcommand`.
    #[must_use]
    pub fn valid_subcommands(
        mut self,
        valid_subcommands: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.valid_subcommands = valid_subcommands.into_iter().map(Into::into).collect();
        self
    }

    /// Set `suggested_arguments`, the arguments clap found close to the one
    /// given: `SuggestedArg`.
    #[must_use]
    pub fn suggested_arguments(
        mut self,
        suggested_arguments: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.suggested_arguments = suggested_arguments.into_iter().map(Into::into).collect();
        self
    }

    /// Set `suggested_inputs` (serialized as `suggested_values`), the values
    /// clap found close to the one given: `SuggestedValue`.
    #[must_use]
    pub fn suggested_inputs(
        mut self,
        suggested_inputs: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.suggested_inputs = suggested_inputs.into_iter().map(Into::into).collect();
        self
    }

    /// Set `suggested_subcommands`, the subcommands clap found close to the one
    /// given: `SuggestedSubcommand`.
    #[must_use]
    pub fn suggested_subcommands(
        mut self,
        suggested_subcommands: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.suggested_subcommands = suggested_subcommands.into_iter().map(Into::into).collect();
        self
    }

    /// Set `suggested_commands`, the commands clap suggests instead:
    /// `SuggestedCommand`.
    #[must_use]
    pub fn suggested_commands(
        mut self,
        suggested_commands: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.suggested_commands = suggested_commands.into_iter().map(Into::into).collect();
        self
    }

    /// Set `conflicts_with`, the arguments the argument cannot be used with:
    /// `PriorArg`.
    #[must_use]
    pub fn conflicts_with(
        mut self,
        conflicts_with: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.conflicts_with = conflicts_with.into_iter().map(Into::into).collect();
        self
    }

    /// Set `received_count` (serialized as `actual_values`), how many values
    /// the argument got: `ActualNumValues`.
    #[must_use]
    pub const fn received_count(mut self, received_count: usize) -> Self {
        self.received_count = Some(received_count);
        self
    }

    /// Set `expected_count` (serialized as `expected_values`), how many values
    /// the argument takes: `ExpectedNumValues`.
    #[must_use]
    pub const fn expected_count(mut self, expected_count: usize) -> Self {
        self.expected_count = Some(expected_count);
        self
    }

    /// Set `min_count` (serialized as `min_values`), the fewest values the
    /// argument takes: `MinValues`.
    #[must_use]
    pub const fn min_count(mut self, min_count: usize) -> Self {
        self.min_count = Some(min_count);
        self
    }

    /// Set `trailing_argument`, the argument that follows `--`: `TrailingArg`.
    #[must_use]
    pub fn trailing_argument(mut self, trailing_argument: impl Into<String>) -> Self {
        self.trailing_argument = Some(trailing_argument.into());
        self
    }

    /// Set `tips`, clap's tips, such as how to pass a value that looks like a
    /// flag: `Suggested`.
    #[must_use]
    pub fn tips(mut self, tips: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.tips = tips.into_iter().map(Into::into).collect();
        self
    }

    /// Set `notes`, messages a CLI's own code attached to the error: `Custom`.
    #[must_use]
    pub fn notes(mut self, notes: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.notes = notes.into_iter().map(Into::into).collect();
        self
    }

    /// Set `suggestions`, concrete suggestions for missing required arguments.
    #[must_use]
    pub fn suggestions(mut self, suggestions: impl IntoIterator<Item = Suggestion>) -> Self {
        self.suggestions = suggestions.into_iter().collect();
        self
    }
}

impl Suggestion {
    /// Build a suggestion from a `candidate` value and its ready-to-run
    /// `command` line.
    #[must_use]
    pub fn new(candidate: impl Into<String>, command: impl Into<String>) -> Self {
        Self {
            candidate: candidate.into(),
            command: command.into(),
            label: None,
            note: None,
        }
    }

    /// Set `label`, a short reason explaining why this value was suggested.
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Set `note`, optional follow-up guidance shown beneath the command.
    #[must_use]
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }
}

#[cfg(all(test, feature = "json"))]
mod tests;
