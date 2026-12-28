use clap::error::ErrorKind;
use indoc::indoc;

use super::{parse_error_text, reason};

#[test]
fn a_parse_error_text_is_claps_message_without_its_prefix() {
    assert_eq!(
        parse_error_text("error: unexpected argument found\n"),
        "unexpected argument found"
    );
    assert_eq!(parse_error_text("no prefix\n"), "no prefix");
    let input = indoc! {"
        error: unexpected argument '--bogus' found

          tip: pass it after --

        Usage: toy
    "};
    let expected = indoc! {"
        unexpected argument '--bogus' found

          tip: pass it after --

        Usage: toy"};
    assert_eq!(parse_error_text(input), expected);
}

#[test]
fn a_reason_is_claps_kind_in_snake_case() {
    assert_eq!(reason(ErrorKind::UnknownArgument), "unknown_argument");
    assert_eq!(
        reason(ErrorKind::MissingRequiredArgument),
        "missing_required_argument"
    );
}

/// Every `ContextKind` of `clap_builder` 4.6.6, with the `parse` field that
/// carries it, or the reason it has none. A kind a later clap adds needs
/// a row here and a field, or a reason.
#[cfg(feature = "error-context")]
mod context {
    use clap::{
        Error as ClapError,
        error::{ContextKind, ContextValue, ErrorKind},
    };

    use crate::app::error_body::parse_failure;

    #[derive(Clone, Copy)]
    enum Home {
        Field(&'static str),
        Without(&'static str),
    }

    #[rstest::rstest]
    #[case::invalid_subcommand(ContextKind::InvalidSubcommand, Home::Field("subcommand"))]
    #[case::invalid_arg(ContextKind::InvalidArg, Home::Field("argument"))]
    #[case::prior_arg(ContextKind::PriorArg, Home::Field("conflicts_with"))]
    #[case::valid_subcommand(ContextKind::ValidSubcommand, Home::Field("valid_subcommands"))]
    #[case::valid_value(ContextKind::ValidValue, Home::Field("valid_values"))]
    #[case::invalid_value(ContextKind::InvalidValue, Home::Field("value"))]
    #[case::actual_num_values(ContextKind::ActualNumValues, Home::Field("actual_values"))]
    #[case::expected_num_values(ContextKind::ExpectedNumValues, Home::Field("expected_values"))]
    #[case::min_values(ContextKind::MinValues, Home::Field("min_values"))]
    #[case::suggested_command(ContextKind::SuggestedCommand, Home::Field("suggested_commands"))]
    #[case::suggested_subcommand(
        ContextKind::SuggestedSubcommand,
        Home::Field("suggested_subcommands")
    )]
    #[case::suggested_arg(ContextKind::SuggestedArg, Home::Field("suggested_arguments"))]
    #[case::suggested_value(ContextKind::SuggestedValue, Home::Field("suggested_values"))]
    #[case::trailing_arg(ContextKind::TrailingArg, Home::Field("trailing_argument"))]
    #[case::suggested(ContextKind::Suggested, Home::Field("tips"))]
    #[case::usage(
        ContextKind::Usage,
        Home::Without("ctl-core renders the usage line itself, as ErrorBody::usage")
    )]
    #[case::custom(ContextKind::Custom, Home::Field("notes"))]
    fn every_kind_of_clap_context_has_a_field_or_a_reason(
        #[case] kind: ContextKind,
        #[case] home: Home,
    ) {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "only the three counts take a number, and every other kind a list"
        )]
        let value = match kind {
            ContextKind::ActualNumValues
            | ContextKind::ExpectedNumValues
            | ContextKind::MinValues => ContextValue::Number(3),
            _ => ContextValue::Strings(vec!["one".to_owned(), "two".to_owned()]),
        };
        let mut error = ClapError::new(ErrorKind::UnknownArgument);
        error.insert(kind, value);
        let parse = serde_json::to_value(parse_failure(&error)).unwrap();
        match home {
            Home::Field(field) => assert!(
                parse.get(field).is_some_and(|part| !part.is_null()),
                "{kind:?} has no {field}: {parse}"
            ),
            Home::Without(reason) => assert_eq!(
                parse,
                serde_json::json!({"reason": "unknown_argument"}),
                "{kind:?}: {reason}"
            ),
        }
    }

    #[test]
    fn a_missing_required_argument_lists_the_arguments_left_out() {
        let mut error = ClapError::new(ErrorKind::MissingRequiredArgument);
        error.insert(
            ContextKind::InvalidArg,
            ContextValue::Strings(vec!["<TO>".to_owned()]),
        );
        let parse = parse_failure(&error);
        assert_eq!(parse.missing, ["<TO>"]);
        assert_eq!(parse.argument, None);
    }
}
