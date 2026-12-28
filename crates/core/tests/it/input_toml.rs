//! Declared input from TOML: parse, validate once, and place every problem on
//! its line and column, as `tests/input.rs` does for YAML.
//!
//! Limits are set through the call tier only: the repository and process
//! tiers are global, and `tests/input_limits.rs` owns them.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use ctl_core::{
    fixture::Suite,
    formatdoc, indoc,
    input::{FieldPath, Format, Formats, Input, Limits, Place, Problem, TOML, Written, YAML},
    validate::{at_least_one, cannot_be_empty, inside_the_repo, one_file_name},
};
use garde::Validate;
use serde::{Deserialize, de::IgnoredAny};

#[derive(Debug, Deserialize, Validate, PartialEq)]
struct Config {
    #[garde(custom(cannot_be_empty("it names the release")))]
    name: String,
    #[garde(custom(at_least_one("label")))]
    labels: Vec<String>,
    #[garde(dive)]
    release: Release,
    #[garde(dive)]
    owner: Owner,
    #[garde(dive)]
    #[serde(default)]
    outputs: Vec<Output>,
}

#[derive(Debug, Deserialize, Validate, PartialEq)]
struct Release {
    #[garde(custom(cannot_be_empty("it names the tag")))]
    tag: String,
}

#[derive(Debug, Deserialize, Validate, PartialEq)]
struct Owner {
    #[garde(custom(cannot_be_empty("it names who answers")))]
    name: String,
}

#[derive(Debug, Deserialize, Validate, PartialEq)]
struct Output {
    #[garde(custom(inside_the_repo))]
    path: PathBuf,
    #[garde(custom(one_file_name))]
    #[serde(default)]
    file: String,
}

fn problem(line: usize, column: usize, field: &str, message: &str) -> Problem {
    Problem::new(message).line(line).column(column).field(field)
}

fn without_spans(problems: Vec<Problem>) -> Vec<Problem> {
    problems
        .into_iter()
        .map(|mut item| {
            item.span = None;
            item
        })
        .collect()
}

#[test]
fn a_valid_file_loads_through_its_extension() {
    let suite = Suite::new("input-toml");
    let root = suite.scenario("valid");
    let path = root.file(
        "app.toml",
        indoc! {"
            name = 'release'
            labels = ['ship']
            owner = { name = 'victor' }

            [release]
            tag = 'v1'

            [[outputs]]
            path = 'docs'
            file = 'a.md'
        "},
    );
    let config: Config = Input::open(&path).unwrap().load().unwrap();
    assert_eq!(config.name, "release");
    assert_eq!(config.labels, ["ship"]);
    assert_eq!(config.owner.name, "victor");
    assert_eq!(config.release.tag, "v1");
    assert_eq!(config.outputs[0].file, "a.md");
}

#[test]
fn every_schema_problem_is_reported_on_its_line_and_column() {
    let suite = Suite::new("input-toml");
    let root = suite.scenario("problems");
    let path = root.file(
        "app.toml",
        indoc! {"
            name = ''
            labels = []
            owner = { name = '' }

            [release]
            tag = ''

            [[outputs]]
            path = 'docs'
            file = 'a.md'

            [[outputs]]
            path = '../outside'
            file = 'nested/b.md'
        "},
    );
    let error = Input::open(&path).unwrap().load::<Config>().unwrap_err();
    let expected = vec![
        problem(1, 8, "name", "cannot be empty — it names the release"),
        problem(2, 10, "labels", "must declare at least one label"),
        problem(
            3,
            18,
            "owner.name",
            "cannot be empty — it names who answers",
        ),
        problem(6, 7, "release.tag", "cannot be empty — it names the tag"),
        problem(13, 8, "outputs[1].path", "must stay inside the repository"),
        problem(14, 8, "outputs[1].file", "must be one file name"),
    ];
    let mut problems = without_spans(error.problems.clone());
    problems.sort_by_key(|problem| problem.line);
    assert_eq!(problems, expected);
    let shown = error.to_string();
    let named = format!(
        "{}:13:8: outputs[1].path: must stay inside the repository",
        path.display()
    );
    assert!(shown.contains(&named), "{shown}");
}

#[test]
fn a_dotted_key_is_placed_on_its_value() {
    let input = Input::new(
        "app.toml",
        indoc! {"
            name = 'release'
            labels = ['ship']
            owner.name = ''
            release.tag = 'v1'
        "},
    )
    .format(&TOML);
    let error = input.load::<Config>().unwrap_err();
    assert_eq!(
        without_spans(error.problems),
        [problem(
            3,
            14,
            "owner.name",
            "cannot be empty — it names who answers"
        )]
    );
}

#[test]
fn a_field_the_file_leaves_out_sits_on_its_nearest_written_table() {
    let input = Input::new(
        "app.toml",
        indoc! {"
            name = 'release'
            labels = ['ship']
            owner = { name = 'victor' }
            release = { tag = 'v1' }

            [[outputs]]
            path = 'docs'
        "},
    )
    .format(&TOML);
    let error = input.load::<Config>().unwrap_err();
    assert_eq!(
        without_spans(error.problems),
        [problem(6, 1, "outputs[0].file", "must be one file name")]
    );
}

#[test]
fn a_parse_error_names_its_line() {
    let input = Input::new(
        "app.toml",
        indoc! {"
            name = 'release'
            labels = ['ship'
        "},
    )
    .format(&TOML);
    let error = input.parse::<Config>().unwrap_err();
    assert_eq!(error.problems.len(), 1, "{error}");
    assert_eq!(error.problems[0].line, Some(2), "{error}");
    assert_eq!(error.problems[0].field, "");
    assert!(!error.problems[0].message.is_empty(), "{error}");
}

#[test]
fn a_type_error_and_a_missing_field_name_their_values() {
    type Ports = BTreeMap<String, u16>;
    let wrong = Input::new(
        "a.toml",
        indoc! {"
            port = 'eighty'
        "},
    )
    .format(&TOML);
    let error = wrong.parse::<Ports>().unwrap_err();
    assert_eq!(error.problems.len(), 1, "{error}");
    assert_eq!(error.problems[0].line, Some(1), "{error}");
    assert_eq!(error.problems[0].column, Some(8), "{error}");
    assert_eq!(error.problems[0].message, "expected an integer");
    let missing = Input::new(
        "b.toml",
        indoc! {"
            labels = ['ship']
        "},
    )
    .format(&TOML);
    let error = missing.parse::<Config>().unwrap_err();
    assert_eq!(
        without_spans(error.problems),
        [problem(1, 1, "", "missing field `name`")],
        "a missing field sits on the enclosing table, here the file's start"
    );
}

#[test]
fn a_duplicate_key_is_refused_on_its_line() {
    type Flags = BTreeMap<String, bool>;
    let duplicate = Input::new(
        "c.toml",
        indoc! {"
            flag = true
            flag = false
        "},
    )
    .format(&TOML);
    let error = duplicate.parse::<Flags>().unwrap_err();
    assert_eq!(error.problems.len(), 1, "{error}");
    assert_eq!(error.problems[0].line, Some(2), "{error}");
    assert_eq!(error.problems[0].column, Some(1), "{error}");
}

#[rstest::rstest]
#[case::toml("toml", "a.toml", &TOML)]
#[case::toml_upper("toml-upper", "b.TOML", &TOML)]
#[case::yaml("yaml", "c.yaml", &YAML)]
#[case::yml("yml", "d.yml", &YAML)]
fn the_format_is_chosen_by_extension(
    #[case] label: &str,
    #[case] name: &str,
    #[case] format: &'static dyn Format,
) {
    let suite = Suite::new("input-toml");
    let root = suite.scenario(label);
    let path = root.file(name, "name = 'release'\n");
    let found = Formats::builtin().of(&path).unwrap();
    assert_eq!(found.name(), format.name(), "{name}");
    assert!(Input::open(&path).is_ok(), "{name}");
}

#[test]
fn unsupported_or_missing_extensions_are_refused() {
    let suite = Suite::new("input-toml");
    let root = suite.scenario("formats-refused");

    let ini = root.file("app.ini", "{}");
    let error = Input::open(&ini).unwrap_err();
    assert_eq!(error.problems.len(), 1, "{error}");
    assert_eq!(error.problems[0].line, None, "{error}");
    assert_eq!(
        error.problems[0].message,
        "unsupported extension .ini; name the file *.json, *.jsonc, *.toml, *.yaml, or *.yml"
    );
    assert!(error.to_string().starts_with(&ini.display().to_string()));

    let bare = root.file("app", "{}");
    assert_eq!(
        Input::open(&bare).unwrap_err().problems[0].message,
        "no file extension; name the file *.json, *.jsonc, *.toml, *.yaml, or *.yml"
    );

    assert!(
        Input::open(Path::new("missing.ini")).is_err(),
        "the extension is refused before the file is read"
    );
}

#[test]
fn a_name_never_changes_the_format_of_text_in_memory() {
    type Names = BTreeMap<String, String>;
    let text = indoc! {"
        name = 'release'
    "};
    let by_name = Input::new("app.toml", text);
    assert!(by_name.parse::<Names>().is_err(), "new is YAML");
    let named = Input::new("app.yaml", text).format(&TOML);
    assert_eq!(named.parse::<Names>().unwrap()["name"], "release");

    let suite = Suite::new("input-toml");
    let root = suite.scenario("read");
    let path = root.file("app.toml", text);
    assert!(
        Input::read(&path).unwrap().parse::<Names>().is_err(),
        "read is YAML whatever the extension"
    );
}

#[test]
fn frontmatter_is_yaml_whatever_the_inputs_format() {
    let file = Input::new(
        "a.md",
        indoc! {"
            ---
            name: release
            ---

            A body.
        "},
    )
    .format(&TOML);
    let (matter, _) = file.frontmatter().unwrap();
    let names: BTreeMap<String, String> = matter.parse().unwrap();
    assert_eq!(names["name"], "release");
}

#[test]
fn text_is_held_to_the_input_byte_limit() {
    let limits = Limits {
        max_reader_input_bytes: Some(10),
        ..Limits::NONE
    };
    let input = Input::new("big.toml", "name = 'release'\n")
        .format(&TOML)
        .limits(limits);
    let error = input.parse::<IgnoredAny>().unwrap_err();
    assert_eq!(error.problems[0].line, None, "{error}");
    assert_eq!(
        error.problems[0].message,
        "is 17 bytes, which exceeds max_reader_input_bytes (10); \
         raise limits.max_reader_input_bytes in .config/input.toml"
    );
}

#[test]
fn nesting_is_held_to_the_depth_limit_at_the_value_that_crosses_it() {
    let nested = Input::new(
        "deep.toml",
        indoc! {"
            a = { b = { c = { d = { e = 1 } } } }
        "},
    )
    .format(&TOML);
    let four = Limits {
        max_depth: Some(4),
        ..Limits::NONE
    };
    let error = nested
        .clone()
        .limits(four)
        .parse::<IgnoredAny>()
        .unwrap_err();
    assert_eq!(
        without_spans(error.problems),
        [problem(
            1,
            23,
            "",
            "exceeds max_depth (4); raise limits.max_depth in .config/input.toml"
        )]
    );
    let five = Limits {
        max_depth: Some(5),
        ..Limits::NONE
    };
    nested.limits(five).parse::<IgnoredAny>().unwrap();
}

#[test]
fn an_array_of_tables_counts_as_two_levels() {
    let input = Input::new(
        "deep.toml",
        indoc! {"
            [[a]]
            b = 1
        "},
    )
    .format(&TOML);
    let two = Limits {
        max_depth: Some(2),
        ..Limits::NONE
    };
    let error = input.clone().limits(two).parse::<IgnoredAny>().unwrap_err();
    assert_eq!(error.problems[0].line, Some(1), "{error}");
    assert!(
        error.problems[0].message.contains("max_depth (2)"),
        "{error}"
    );
    let three = Limits {
        max_depth: Some(3),
        ..Limits::NONE
    };
    input.limits(three).parse::<IgnoredAny>().unwrap();
}

#[test]
fn the_node_limit_names_the_value_that_crosses_it() {
    let items = vec!["1"; 30].join(", ");
    let wide = Input::new(
        "wide.toml",
        formatdoc! {"
            values = [{items}]
        "},
    )
    .format(&TOML);
    let twenty = Limits {
        max_nodes: Some(20),
        ..Limits::NONE
    };
    let error = wide
        .clone()
        .limits(twenty)
        .parse::<IgnoredAny>()
        .unwrap_err();
    assert_eq!(
        without_spans(error.problems),
        [problem(
            1,
            65,
            "",
            "exceeds max_nodes (20); raise limits.max_nodes in .config/input.toml"
        )],
        "the root, the array, and 18 items make 20; the 19th item crosses"
    );
    let roomy = Limits {
        max_nodes: Some(32),
        ..Limits::NONE
    };
    wide.limits(roomy).parse::<IgnoredAny>().unwrap();
}

#[test]
fn a_yaml_only_limit_has_no_effect_on_toml() {
    let input = Input::new(
        "a.toml",
        indoc! {"
            name = 'release'
        "},
    )
    .format(&TOML)
    .limits(Limits {
        max_aliases: Some(0),
        max_documents: Some(0),
        ..Limits::NONE
    });
    input.parse::<IgnoredAny>().unwrap();
}

#[test]
fn nesting_past_the_parsers_own_bound_is_refused_on_a_line() {
    let open = "[".repeat(100);
    let close = "]".repeat(100);
    let input = Input::new(
        "deep.toml",
        formatdoc! {"
            a = {open}1{close}
        "},
    )
    .format(&TOML)
    .limits(Limits {
        max_depth: Some(1000),
        ..Limits::NONE
    });
    let error = input.parse::<IgnoredAny>().unwrap_err();
    assert_eq!(error.problems.len(), 1, "{error}");
    assert_eq!(error.problems[0].line, Some(1), "{error}");
}

#[derive(Debug, Deserialize, Validate, PartialEq)]
struct Globs {
    #[garde(dive)]
    files: BTreeMap<String, Entry>,
}

#[derive(Debug, Deserialize, Validate, PartialEq)]
struct Entry {
    #[garde(custom(cannot_be_empty("it names the label")))]
    label: String,
}

const GLOBS: &str = indoc! {r#"
    [files."docs/**/*.md"]
    label = ''

    [files."src/lib.rs"]
    label = ''
"#};

fn glob_label(glob: &str) -> FieldPath {
    FieldPath::root().key("files").key(glob).key("label")
}

#[test]
fn a_problem_under_a_key_that_holds_dots_stars_and_slashes_lands_on_that_key() {
    let error = Input::new_with_format("globs.toml", GLOBS, &TOML)
        .load::<Globs>()
        .unwrap_err();
    let message = "cannot be empty — it names the label";
    let mut problems = without_spans(error.problems);
    problems.sort_by_key(|problem| problem.line);
    assert_eq!(
        problems,
        [
            problem(2, 9, "files.docs/**/*.md.label", message),
            problem(5, 9, "files.src/lib.rs.label", message),
        ]
    );
}

fn pair(place: Option<Place>) -> Option<(usize, usize)> {
    place.map(|at| (at.line, at.column))
}

#[test]
fn a_key_is_placed_where_it_is_written_and_its_value_where_it_starts() {
    let input = Input::new_with_format("globs.toml", GLOBS, &TOML);
    let label = glob_label("src/lib.rs");
    assert_eq!(pair(input.place(&label)), Some((5, 9)));
    assert_eq!(pair(input.place_key(&label)), Some((5, 1)));
    let glob = FieldPath::root().key("files").key("docs/**/*.md");
    assert_eq!(pair(input.place_key(&glob)), Some((1, 8)));
    let missing = FieldPath::root().key("files").key("missing");
    assert_eq!(pair(input.place_key(&missing)), Some((1, 2)));
    assert_eq!(
        pair(input.place_key(&FieldPath::root())),
        pair(input.place(&FieldPath::root()))
    );
}

#[test]
fn an_array_item_has_no_key() {
    let text = indoc! {"
        [[items]]
        name = 'a'
        [[items]]
        name = 'b'
    "};
    let input = Input::new_with_format("items.toml", text, &TOML);
    let items = FieldPath::root().key("items");
    assert_eq!(pair(input.place_key(&items)), Some((1, 3)));
    let second = items.index(1);
    assert_eq!(input.place_key(&second), input.place(&second));
    assert_eq!(pair(input.place_key(&second.key("name"))), Some((4, 1)));
}

#[test]
fn a_text_over_the_size_limit_is_not_placed() {
    let limit = Limits {
        max_reader_input_bytes: Some(10),
        ..Limits::NONE
    };
    let input = Input::new_with_format("globs.toml", GLOBS, &TOML).limits(limit);
    assert_eq!(input.place(&glob_label("src/lib.rs")), None);
    assert_eq!(input.place_key(&glob_label("src/lib.rs")), None);
    let problem = input.problem_at(&glob_label("src/lib.rs"), "is not a known label");
    assert_eq!((problem.line, problem.column), (None, None));
}

#[test]
fn a_later_check_is_placed_through_place() {
    let input = Input::new_with_format("globs.toml", GLOBS, &TOML);
    let at = input.place(&glob_label("src/lib.rs")).unwrap();
    assert_eq!((at.line, at.column), (5, 9));
    let placed = input.problem_at(&glob_label("docs/**/*.md"), "is not a known label");
    assert!(placed.span.is_some(), "problem_at should record byte span");
    assert_eq!(
        without_spans(vec![placed]),
        [problem(
            2,
            9,
            "files.docs/**/*.md.label",
            "is not a known label"
        )]
    );
    let files = input.place(&FieldPath::root().key("files")).unwrap();
    assert_eq!(input.place(&glob_label("docs/**/*.rs")), Some(files));
}

#[derive(Debug, Deserialize, Validate)]
struct Shipped {
    #[garde(dive)]
    assets: Assets,
}

#[derive(Debug, Deserialize, Validate)]
// ast-grep-ignore: serde-buffered-input -- tests TOML Input::flattened spans
struct Assets {
    #[serde(flatten)]
    #[garde(dive)]
    targets: BTreeMap<String, Target>,
}

#[derive(Debug, Deserialize, Validate)]
struct Target {
    #[garde(custom(at_least_one("file")))]
    files: Vec<String>,
}

#[test]
fn a_problem_under_a_declared_flattened_field_sits_on_its_toml_value() {
    let text = indoc! {"
        [assets.linux-x64]
        files = []
    "};
    let error = Input::new_with_format("ver.toml", text, &TOML)
        .flattened(FieldPath::root().key("assets").key("targets"))
        .load::<Shipped>()
        .unwrap_err();
    assert_eq!(
        without_spans(error.problems),
        [problem(
            2,
            9,
            "assets.linux-x64.files",
            "must declare at least one file"
        )]
    );
}

#[test]
fn the_top_level_lists_each_entry_with_its_span_style_and_string() {
    let input = Input::new_with_format(
        "page.toml",
        indoc! {r#"
        title = 'Basic'
        quoted = "double"
        multi = """
        a
        b"""
        literal = '''x'''
        number = 12
        date = 2001-01-01
        list = [1, 2]
        [table]
        inner = "x"
        "#},
        &TOML,
    );
    let rows: Vec<_> = input
        .top_level()
        .unwrap()
        .into_iter()
        .map(|entry| (entry.key, entry.written, entry.string))
        .collect();
    assert_eq!(
        rows,
        [
            (
                "title".to_owned(),
                Written::SingleQuoted,
                Some("Basic".to_owned())
            ),
            (
                "quoted".to_owned(),
                Written::DoubleQuoted,
                Some("double".to_owned())
            ),
            (
                "multi".to_owned(),
                Written::MultilineBasic,
                Some(
                    indoc! {"
                        a
                        b"}
                    .to_owned(),
                ),
            ),
            (
                "literal".to_owned(),
                Written::MultilineLiteral,
                Some("x".to_owned())
            ),
            ("number".to_owned(), Written::Plain, None),
            ("date".to_owned(), Written::Plain, None),
            ("list".to_owned(), Written::Collection, None),
            ("table".to_owned(), Written::Collection, None),
        ]
    );
}

#[test]
fn a_toml_value_span_holds_its_quotes() {
    let input = Input::new_with_format(
        "page.toml",
        indoc! {r#"
            a = "x"
            b = 'y'
        "#},
        &TOML,
    );
    let spans: Vec<_> = input
        .top_level()
        .unwrap()
        .into_iter()
        .map(|entry| input.text()[entry.span].to_owned())
        .collect();
    assert_eq!(spans, [r#""x""#, "'y'"]);
}

#[test]
fn a_toml_text_that_does_not_parse_lists_nothing() {
    let input = Input::new_with_format("page.toml", "a = \n", &TOML);
    let error = input.top_level().unwrap_err();
    assert_eq!(error.problems[0].line, Some(1), "{error}");
}
