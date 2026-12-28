//! Declared input: parse, validate once, and place every problem.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use ctl_core::{
    indoc,
    input::{FieldPath, Input, InputError, Place, Problem},
    validate::{at_least_one, cannot_be_empty, inside_the_repo, one_file_name},
};
use garde::Validate;
use serde::{Deserialize, de::DeserializeOwned};

mod entries;

#[derive(Debug, Deserialize, Validate, PartialEq)]
struct Config {
    #[garde(custom(cannot_be_empty("it names the release")))]
    name: String,
    #[garde(custom(at_least_one("label")))]
    labels: Vec<String>,
    #[garde(dive)]
    #[serde(default)]
    outputs: Vec<Output>,
}

#[derive(Debug, Deserialize, Validate, PartialEq)]
struct Output {
    #[garde(custom(inside_the_repo))]
    path: PathBuf,
    #[garde(custom(one_file_name))]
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
fn a_cli_reports_a_whole_file_refusal_in_ctl_core_s_format() {
    let error = InputError::whole("compose.yaml", "the file names no service");
    assert_eq!(error.name, "compose.yaml");
    assert_eq!(error.io_failure(), None);
    assert_eq!(error.problems, [Problem::new("the file names no service")]);
    assert_eq!(error.to_string(), "compose.yaml: the file names no service");
}

#[test]
fn a_cli_reports_its_own_placed_problems_in_ctl_core_s_format() {
    let input = Input::new(
        "compose.yaml",
        indoc! {"
        services:
          dev:
            image: nixos
            privileged: true
    "},
    );
    let path = FieldPath::root()
        .key("services")
        .key("dev")
        .key("privileged");
    let place = input.place(&path);
    assert_eq!(InputError::try_new(input.name(), []), None);
    let error = InputError::try_new(
        input.name(),
        [
            Problem {
                line: place.map(|place| place.line),
                column: place.map(|place| place.column),
                span: place.map(Place::span),
                field: path.to_string(),
                message: "this host runs no privileged service".to_owned(),
            },
            problem(1, 1, "services", "name one service at most"),
        ],
    )
    .unwrap();
    assert_eq!(error.io_failure(), None);
    let expected = indoc! {"
        compose.yaml:4:17: services.dev.privileged: this host runs no privileged service
        compose.yaml:1:1: services: name one service at most"};
    assert_eq!(error.to_string(), expected);
}

#[test]
fn a_valid_file_loads() {
    let input = Input::new(
        "ver.yaml",
        indoc! {"
        name: release
        labels: [ship]
    "},
    );
    let config: Config = input.load().unwrap();
    assert_eq!(config.name, "release");
    assert_eq!(config.labels, ["ship"]);
}

#[test]
fn every_schema_problem_is_reported_on_its_line() {
    let input = Input::new(
        "ver.yaml",
        indoc! {"
        name: ''
        labels: []
        outputs:
          - path: docs
            file: a.md
          - path: ../outside
            file: nested/b.md
    "},
    );
    let error = input.load::<Config>().unwrap_err();
    let expected = vec![
        problem(1, 7, "name", "cannot be empty — it names the release"),
        problem(2, 9, "labels", "must declare at least one label"),
        problem(6, 11, "outputs[1].path", "must stay inside the repository"),
        problem(7, 11, "outputs[1].file", "must be one file name"),
    ];
    let mut problems = without_spans(error.problems.clone());
    problems.sort_by_key(|problem| problem.line);
    assert_eq!(problems, expected);
    let shown = error.to_string();
    assert!(
        shown.contains("ver.yaml:6:11: outputs[1].path: must stay inside the repository"),
        "{shown}"
    );
}

#[test]
fn the_reader_refuses_loose_booleans_duplicate_keys_and_merge_keys() {
    type Flags = BTreeMap<String, bool>;
    let loose = Input::new(
        "a.yaml",
        indoc! {"
        flag: yes
    "},
    );
    let loose_error = loose.parse::<Flags>().unwrap_err();
    assert_eq!(loose_error.problems[0].line, Some(1), "{loose_error}");
    let duplicate = Input::new(
        "b.yaml",
        indoc! {"
        flag: true
        flag: false
    "},
    );
    let error = duplicate.parse::<Flags>().unwrap_err();
    assert_eq!(error.problems[0].line, Some(2), "{error}");
    let merged = Input::new(
        "c.yaml",
        indoc! {"
        base: &base
          flag: true
        copy:
          <<: *base
    "},
    );
    let merged_error = merged.parse::<BTreeMap<String, Flags>>().unwrap_err();
    assert!(
        merged_error.to_string().contains("c.yaml:"),
        "{merged_error}"
    );
}

#[test]
fn frontmatter_problems_keep_the_files_line_numbers() {
    #[derive(Debug, Deserialize, Validate)]
    struct Fragment {
        #[garde(custom(cannot_be_empty("it names the package")))]
        package: String,
    }
    let file = Input::new(
        ".changeset/a.md",
        indoc! {"
        ---
        package: ''
        ---

        A summary.
    "},
    );
    let (matter, body) = file.frontmatter().unwrap();
    assert_eq!(body.trim(), "A summary.");
    let error = matter.load::<Fragment>().unwrap_err();
    assert_eq!(error.problems[0].line, Some(2), "{error}");
    let list = Input::new(
        ".changeset/b.md",
        indoc! {"
        ---
        - package
        ---
    "},
    );
    let (matter, _) = list.frontmatter().unwrap();
    let error = matter.parse::<Fragment>().unwrap_err();
    assert_eq!(error.problems[0].line, Some(2), "{error}");
    assert!(!error.problems[0].message.contains("line"), "{error}");
    let plain = Input::new(
        "b.md",
        indoc! {"
        No frontmatter here.
    "},
    );
    assert!(plain.frontmatter().is_none());
}

#[test]
fn an_alias_error_names_where_its_value_is_defined_in_the_file() {
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "only the error is read")]
    struct Copied {
        base: BTreeMap<String, String>,
        copy: Port,
    }
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "only the error is read")]
    struct Port {
        port: u16,
    }
    let file = Input::new(
        "a.md",
        indoc! {"
        ---
        base: &b
          port: eighty
        copy: *b
        ---
    "},
    );
    let (matter, _) = file.frontmatter().unwrap();
    let error = matter.parse::<Copied>().unwrap_err();
    assert_eq!(error.problems[0].line, Some(4), "{error}");
    assert_eq!(error.problems[0].column, Some(7), "{error}");
    assert_eq!(
        error.problems[0].message,
        "expected an integer (defined at line 3, column 9)"
    );
}

#[test]
fn an_alias_reached_through_another_alias_names_the_failing_value() {
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "only the error is read")]
    struct Copied {
        base: BTreeMap<String, String>,
        outer: BTreeMap<String, BTreeMap<String, String>>,
        copy: Wrapped,
    }
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "only the error is read")]
    struct Wrapped {
        nested: Port,
    }
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "only the error is read")]
    struct Port {
        port: u16,
    }
    let file = Input::new(
        "a.md",
        indoc! {"
        ---
        base: &b
          port: eighty
        outer: &o
          nested: *b
        copy: *o
        ---
    "},
    );
    let (matter, _) = file.frontmatter().unwrap();
    let error = matter.parse::<Copied>().unwrap_err();
    assert_eq!(error.problems[0].line, Some(6), "{error}");
    assert_eq!(error.problems[0].column, Some(7), "{error}");
    assert_eq!(
        error.problems[0].message,
        "expected an integer (defined at line 3, column 9)"
    );
}

#[rstest::rstest]
fn a_path_that_leaves_the_repository_is_refused(
    #[values("/etc/passwd", "../up", "docs/../../up")] outside: &str,
) {
    assert!(
        inside_the_repo(Path::new(outside), &()).is_err(),
        "{outside}"
    );
}

#[rstest::rstest]
fn a_path_inside_the_repository_is_accepted(#[values("docs", "docs/a.md", "./docs")] inside: &str) {
    assert!(inside_the_repo(Path::new(inside), &()).is_ok(), "{inside}");
}

/// What a user reads for one malformed file.
fn report<T: DeserializeOwned>(name: &str, text: &str) -> String {
    match Input::new(name, text).parse::<T>() {
        Ok(_) => format!("{name}: parsed"),
        Err(error) => error.to_string(),
    }
}

/// Every problem report the loader writes from serde-saphyr's wording, one
/// line each. The three ledgers repeat the files a real qctl run reported
/// on. Control characters in a value or key come out escaped.
#[test]
fn problem_reports_keep_their_wording() {
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "only the error is read")]
    struct Ledger {
        schema_version: u32,
        prefix: String,
        #[serde(default)]
        queue: Vec<BTreeMap<String, String>>,
    }
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "only the error is read")]
    struct Port {
        port: u16,
    }
    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    #[expect(dead_code, reason = "only the error is read")]
    struct Strict {
        name: String,
    }
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "lowercase")]
    enum Mode {
        Fast,
    }
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "only the error is read")]
    struct Moded {
        mode: Mode,
    }
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "only the error is read")]
    struct Copied {
        base: BTreeMap<String, String>,
        copy: Port,
    }
    type Flags = BTreeMap<String, bool>;
    let reports = [
        report::<Ledger>(
            "twice.yaml",
            indoc! {"
            schema_version: 5
            prefix: QCTL
            prefix: QCTL
            queue: []
        "},
        ),
        report::<Ledger>(
            "block.yaml",
            indoc! {"
            schema_version: 5
            prefix: QCTL
            queue: [
              - id: QCTL-001
            ]
        "},
        ),
        report::<Ledger>(
            "open.yaml",
            indoc! {"
            schema_version: 5
            prefix: QCTL
            queue: [
        "},
        ),
        report::<Flags>("loose.yaml", "flag: yes\n"),
        report::<BTreeMap<String, Flags>>(
            "merge.yaml",
            indoc! {"
            base: &base
              flag: true
            copy:
              <<: *base
        "},
        ),
        report::<Port>("port.yaml", "port: eighty\n"),
        report::<Strict>(
            "strict.yaml",
            indoc! {r#"
                name: a
                "ex\u2028tra": b
            "#},
        ),
        report::<Moded>("mode.yaml", "mode: \"sl\\aow\"\n"),
        report::<Copied>(
            "alias.yaml",
            indoc! {"
            base: &b
              port: eighty
            copy: *b
        "},
        ),
    ];
    insta::assert_snapshot!("problem_reports", reports.join("\n"));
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

const GLOBS: &str = indoc! {"
    files:
      'docs/**/*.md':
        label: ''
      src/lib.rs:
        label: ''
      a[b]:
        label: ''
"};

fn glob_label(glob: &str) -> FieldPath {
    FieldPath::root().key("files").key(glob).key("label")
}

#[test]
fn a_problem_under_a_key_that_holds_dots_stars_and_slashes_lands_on_that_key() {
    let error = Input::new("globs.yaml", GLOBS).load::<Globs>().unwrap_err();
    let message = "cannot be empty — it names the label";
    let mut problems = without_spans(error.problems);
    problems.sort_by_key(|problem| problem.line);
    assert_eq!(
        problems,
        [
            problem(3, 12, "files.docs/**/*.md.label", message),
            problem(5, 12, "files.src/lib.rs.label", message),
            problem(7, 12, "files.a[b].label", message),
        ]
    );
}

#[test]
fn a_later_check_is_placed_through_place() {
    let input = Input::new("globs.yaml", GLOBS);
    let at = input.place(&glob_label("docs/**/*.md")).unwrap();
    assert_eq!((at.line, at.column), (3, 12));
    let at = input.place(&glob_label("a[b]")).unwrap();
    assert_eq!((at.line, at.column), (7, 12));
    let placed = input.problem_at(&glob_label("docs/**/*.md"), "is not a known label");
    assert!(placed.span.is_some(), "problem_at should record byte span");
    assert_eq!(
        without_spans(vec![placed]),
        [problem(
            3,
            12,
            "files.docs/**/*.md.label",
            "is not a known label"
        )]
    );
}

fn pair(place: Option<Place>) -> Option<(usize, usize)> {
    place.map(|at| (at.line, at.column))
}

#[test]
fn a_key_is_placed_where_it_is_written_and_its_value_where_it_starts() {
    let input = Input::new("globs.yaml", GLOBS);
    let glob = FieldPath::root().key("files").key("docs/**/*.md");
    assert_eq!(
        pair(input.place(&glob)),
        Some((3, 5)),
        "a block mapping starts below its key"
    );
    assert_eq!(pair(input.place_key(&glob)), Some((2, 3)));
    let label = glob_label("docs/**/*.md");
    assert_eq!(pair(input.place(&label)), Some((3, 12)));
    assert_eq!(pair(input.place_key(&label)), Some((3, 5)));
    let bracket = FieldPath::root().key("files").key("a[b]");
    assert_eq!(pair(input.place_key(&bracket)), Some((6, 3)));
}

#[test]
fn a_path_the_file_lacks_gives_the_key_of_its_nearest_ancestor() {
    let input = Input::new("globs.yaml", GLOBS);
    let missing = FieldPath::root().key("files").key("missing").key("label");
    assert_eq!(pair(input.place_key(&missing)), Some((1, 1)));
    assert_eq!(
        pair(input.place_key(&FieldPath::root())),
        pair(input.place(&FieldPath::root()))
    );
}

#[test]
fn an_item_has_no_key_and_a_flow_mapping_is_placed_on_its_line() {
    let input = Input::new(
        "list.yaml",
        indoc! {"
            vocab:
              - a
              - b
            flow: {styles: [x], vocab: []}
        "},
    );
    let list = FieldPath::root().key("vocab");
    assert_eq!(pair(input.place_key(&list)).map(|at| at.0), Some(1));
    assert_eq!(pair(input.place(&list)).map(|at| at.0), Some(2));
    let later = list.index(1);
    assert_eq!(pair(input.place_key(&later)).map(|at| at.0), Some(3));
    assert_eq!(input.place_key(&later), input.place(&later));
    let flow = FieldPath::root().key("flow");
    assert_eq!(
        pair(input.place_key(&flow.clone().key("styles"))),
        Some((4, 8))
    );
    assert_eq!(pair(input.place_key(&flow.key("vocab"))), Some((4, 21)));
}

#[test]
fn a_path_the_file_lacks_is_placed_at_its_nearest_ancestor() {
    let input = Input::new("globs.yaml", GLOBS);
    let files = input.place(&FieldPath::root().key("files")).unwrap();
    assert_eq!(input.place(&glob_label("docs/**/*.rs")), Some(files));
    assert_eq!(
        input.place(&FieldPath::root().key("files").key("missing")),
        Some(files)
    );
}

#[test]
fn a_text_that_does_not_parse_places_nothing() {
    let input = Input::new("bad.yaml", "files: [\n");
    assert_eq!(input.place(&glob_label("docs/**/*.md")), None);
    let problem = input.problem_at(&glob_label("docs/**/*.md"), "is not a known label");
    assert_eq!((problem.line, problem.column), (None, None));
}

#[test]
fn a_frontmatter_place_keeps_the_line_of_the_whole_file() {
    let file = Input::new(
        "note.md",
        indoc! {"
            ---
            files:
              'a.b':
                label: x
            ---
            body
        "},
    );
    let (matter, _) = file.frontmatter().unwrap();
    let at = matter.place(&glob_label("a.b")).unwrap();
    assert_eq!((at.line, at.column), (4, 12));
}

/// A release schema whose targets and jobs are flattened maps, as verctl's
/// `assets` holds its targets.
#[derive(Debug, Deserialize, Validate)]
struct Shipped {
    #[garde(dive)]
    assets: Assets,
    #[garde(dive)]
    #[serde(default)]
    ci: Jobs,
}

#[derive(Debug, Deserialize, Validate)]
// ast-grep-ignore: serde-buffered-input -- tests Input::flattened span mapping
struct Assets {
    #[serde(flatten)]
    #[garde(dive)]
    targets: BTreeMap<String, Target>,
}

#[derive(Debug, Default, Deserialize, Validate)]
// ast-grep-ignore: serde-buffered-input -- tests Input::flattened span mapping
struct Jobs {
    #[serde(flatten)]
    #[garde(dive)]
    jobs: BTreeMap<String, Target>,
}

#[derive(Debug, Deserialize, Validate)]
struct Target {
    #[garde(custom(at_least_one("file")))]
    files: Vec<String>,
}

const SHIPPED: &str = indoc! {"
    assets:
      linux-x64:
        files: []
      a.b/c:
        files: []
      targets:
        files: []
    ci:
      lint:
        files: []
"};

/// `problems` ordered by place and field.
fn ordered(mut problems: Vec<Problem>) -> Vec<Problem> {
    problems.sort_by_key(|problem| (problem.line, problem.column, problem.field.clone()));
    problems
}

fn assets_targets() -> FieldPath {
    FieldPath::root().key("assets").key("targets")
}

#[test]
fn a_problem_under_a_declared_flattened_field_sits_where_the_file_writes_it() {
    let error = Input::new("ver.yaml", SHIPPED)
        .flattened(assets_targets())
        .flattened(FieldPath::root().key("ci").key("jobs"))
        .load::<Shipped>()
        .unwrap_err();
    let message = "must declare at least one file";
    assert_eq!(
        without_spans(ordered(error.problems)),
        [
            problem(3, 12, "assets.linux-x64.files", message),
            problem(5, 12, "assets.a.b/c.files", message),
            problem(7, 12, "assets.targets.files", message),
            problem(10, 12, "ci.lint.files", message),
        ]
    );
}

/// Undeclared, each `assets` path walks into the target named `targets`, the
/// one key `targets` the file holds, and stops there.
#[test]
fn an_undeclared_or_unmatched_flattened_field_places_as_garde_names_it() {
    let message = "must declare at least one file";
    let undeclared = without_spans(ordered(
        Input::new("ver.yaml", SHIPPED)
            .load::<Shipped>()
            .unwrap_err()
            .problems,
    ));
    assert_eq!(
        undeclared,
        [
            problem(7, 5, "assets.targets.a.b/c.files", message),
            problem(7, 5, "assets.targets.linux-x64.files", message),
            problem(7, 5, "assets.targets.targets.files", message),
            problem(9, 3, "ci.jobs.lint.files", message),
        ]
    );
    let unmatched = without_spans(ordered(
        Input::new("ver.yaml", SHIPPED)
            .flattened(FieldPath::root().key("release").key("targets"))
            .load::<Shipped>()
            .unwrap_err()
            .problems,
    ));
    assert_eq!(unmatched, undeclared);
}
