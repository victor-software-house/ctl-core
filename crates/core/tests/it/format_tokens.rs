//! `FormatName`, the names `--format` accepts, and the message for one it does
//! not.
use ctl_core::format::FormatName;

#[rstest::rstest]
#[case::pretty(FormatName::PRETTY, "pretty")]
#[case::json(FormatName::JSON, "json")]
#[case::tsv(FormatName::TSV, "tsv")]
#[case::csv(FormatName::CSV, "csv")]
#[case::markdown(FormatName::MARKDOWN, "markdown")]
fn the_built_in_names_read_as_their_text(#[case] name: FormatName, #[case] text: &'static str) {
    assert_eq!(name.as_str(), text);
    assert_eq!(name.to_string(), text);
    assert_eq!(FormatName::new(text), name);
}

#[test]
fn a_name_is_equal_to_the_name_of_the_same_text_only() {
    assert_eq!(FormatName::new("yaml"), FormatName::new("yaml"));
    assert_ne!(FormatName::new("yaml"), FormatName::JSON);
    assert_ne!(FormatName::new("JSON"), FormatName::JSON);
}

#[cfg(feature = "json")]
#[test]
fn a_name_serializes_as_its_text() {
    let text = serde_json::to_string(&FormatName::CSV).unwrap();
    assert_eq!(text, r#""csv""#);
}

#[cfg(feature = "cli")]
mod parser {
    use clap::error::ErrorKind;
    use clap::{CommandFactory, Parser};
    use ctl_core::OutputArgs;
    use ctl_core::format::FormatName;

    #[derive(Parser, Debug)]
    struct Toy {
        #[command(flatten)]
        output: OutputArgs,
    }

    #[rstest::rstest]
    #[case::pretty("pretty", FormatName::PRETTY)]
    #[case::json("json", FormatName::JSON)]
    #[case::tsv("tsv", FormatName::TSV)]
    #[case::csv("csv", FormatName::CSV)]
    #[case::markdown("markdown", FormatName::MARKDOWN)]
    fn the_built_in_names_parse(#[case] text: &str, #[case] name: FormatName) {
        let toy = Toy::try_parse_from(["toy", "--format", text]).unwrap();
        assert_eq!(toy.output.format, Some(name), "{text}");
    }

    #[rstest::rstest]
    #[case::empty("")]
    #[case::uppercase_json("JSON")]
    #[case::yaml("yaml")]
    #[case::xml("xml")]
    #[case::human("human")]
    fn a_name_the_list_lacks_is_refused_with_the_names_it_has(#[case] text: &str) {
        let error = Toy::try_parse_from(["toy", "--format", text]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidValue, "{text:?}");
        let message = error.to_string();
        assert!(
            message.contains(&format!(
                "unknown format `{text}`; use one of pretty, json, tsv, csv, markdown"
            )),
            "{message}"
        );
    }

    #[test]
    fn the_possible_values_carry_their_help_lines() {
        let command = Toy::command();
        let format = command
            .get_arguments()
            .find(|arg| arg.get_id() == "format")
            .unwrap();
        let values = format.get_possible_values();
        let listed = values
            .iter()
            .map(|value| (value.get_name(), value.get_help().map(ToString::to_string)))
            .collect::<Vec<_>>();
        assert_eq!(
            listed,
            [
                ("pretty", Some("Human text, optionally coloured".to_owned())),
                ("json", Some("Machine JSON. Never contains ANSI".to_owned())),
                (
                    "tsv",
                    Some("Tab-separated lines, one record per line".to_owned())
                ),
                ("csv", Some("Comma-separated values (RFC 4180)".to_owned())),
                ("markdown", Some("Markdown tables and text".to_owned())),
            ]
        );
    }
}
