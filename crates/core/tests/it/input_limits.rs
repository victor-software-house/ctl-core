//! Input limits: the stated defaults unless overridden, field by field, by
//! the call, then the repository, then the process.
//!
//! The repository and process tiers are global, so every test that sets one
//! runs in this binary's single sequence test, and the other tests set every
//! field they depend on through the call tier.
use std::iter;
use std::path::Path;

use ctl_core::fixture::Suite;
use ctl_core::indoc;
use ctl_core::input::{
    FieldPath, Input, Limits, Loosened, REPO_FILE, set_default_limits, use_repo_limits,
};
use serde::de::IgnoredAny;

use crate::common::child::{self, Scope};

const CHILD: Scope = Scope::new("CTL_CORE_INPUT_LIMITS_CHILD", "input_limits");

/// Mappings nested `depth` deep, one key per level.
fn nested(depth: usize) -> String {
    let keys = (0..depth)
        .map(|level| format!("{}a:", "  ".repeat(level)))
        .collect::<Vec<_>>()
        .join("\n");
    format!("{keys} 1\n")
}

fn depth(limit: usize) -> Limits {
    Limits {
        max_depth: Some(limit),
        ..Limits::NONE
    }
}

/// The message of the one problem a parse reports, or `None` if it parsed.
fn refusal(input: &Input) -> Option<String> {
    let error = input.parse::<IgnoredAny>().err()?;
    assert_eq!(error.problems.len(), 1, "{error}");
    Some(error.problems[0].message.clone())
}

#[test]
fn a_limit_error_names_the_limit_the_file_and_where_to_raise_it() {
    let input = Input::new("deep.yaml", nested(6)).limits(depth(4));
    let error = input.parse::<IgnoredAny>().unwrap_err();
    let shown = error.to_string();
    assert!(shown.starts_with("deep.yaml:"), "{shown}");
    assert!(
        shown.ends_with("exceeds max_depth (4); raise limits.max_depth in .config/input.toml"),
        "{shown}"
    );
    assert!(error.problems[0].line.is_some(), "{shown}");
}

/// Nine anchors, each a list of ten aliases of the one before.
fn alias_bomb() -> String {
    let first = format!("l0: &l0 [{}]\n", ["x"; 10].join(", "));
    let rest = (1..9).map(|level| {
        let aliases = vec![format!("*l{}", level - 1); 10].join(", ");
        format!("l{level}: &l{level} [{aliases}]\n")
    });
    iter::once(first).chain(rest).collect()
}

#[test]
fn nested_aliases_past_the_replay_limit_are_one_problem_naming_the_field() {
    let limits = Limits {
        max_total_replayed_events: Some(1000),
        max_depth: Some(Limits::DEFAULT_MAX_DEPTH),
        max_nodes: Some(Limits::DEFAULT_MAX_NODES),
        max_reader_input_bytes: Some(Limits::DEFAULT_MAX_READER_INPUT_BYTES),
        ..Limits::NONE
    };
    let input = Input::new("bomb.yaml", alias_bomb()).limits(limits);
    let error = input.parse::<IgnoredAny>().unwrap_err();
    assert_eq!(error.problems.len(), 1, "{error}");
    assert!(
        error.problems[0].message.ends_with(
            "exceeds max_total_replayed_events (1000); \
             raise limits.max_total_replayed_events in .config/input.toml \
             (defined at line 1, column 10)"
        ),
        "{error}"
    );
}

/// A node budget the definitions fit and the replays of `*x` do not.
#[test]
fn a_node_budget_breached_inside_a_replay_names_the_limit_and_the_definition() {
    let limits = Limits {
        max_nodes: Some(9),
        max_depth: Some(Limits::DEFAULT_MAX_DEPTH),
        max_reader_input_bytes: Some(Limits::DEFAULT_MAX_READER_INPUT_BYTES),
        ..Limits::NONE
    };
    let input = Input::new(
        "replay.yaml",
        indoc! {"
            a: &x [1, 2]
            b: [*x, *x, *x]
        "},
    )
    .limits(limits);
    let error = input.parse::<IgnoredAny>().unwrap_err();
    assert_eq!(error.problems.len(), 1, "{error}");
    let problem = &error.problems[0];
    assert_eq!(
        (problem.line, problem.column, problem.message.as_str()),
        (
            Some(2),
            Some(5),
            "exceeds max_nodes (9); raise limits.max_nodes in .config/input.toml \
             (defined at line 1, column 11)"
        )
    );
}

#[test]
fn text_already_in_memory_is_held_to_the_input_byte_limit() {
    let limits = Limits {
        max_reader_input_bytes: Some(10),
        ..Limits::NONE
    };
    let input = Input::new("big.yaml", "a: 12345678901234\n").limits(limits);
    let error = input.parse::<IgnoredAny>().unwrap_err();
    assert_eq!(error.problems[0].line, None, "{error}");
    assert_eq!(
        error.problems[0].message,
        "is 18 bytes, which exceeds max_reader_input_bytes (10); \
         raise limits.max_reader_input_bytes in .config/input.toml"
    );
}

#[test]
fn the_call_then_the_repository_then_the_process_decide_each_field() {
    if child::in_child(
        CHILD,
        "the_call_then_the_repository_then_the_process_decide_each_field",
        &[],
    )
    .is_some()
    {
        return;
    }
    let suite = Suite::new("input-limits");
    let six = Input::new("six.yaml", nested(6));

    assert_eq!(refusal(&six), None, "serde-saphyr's depth 64 admits six");
    let first = FieldPath::root().key("a");
    assert!(six.place(&first).is_some(), "placed under the defaults");

    set_default_limits(depth(4));
    assert!(
        six.place(&first).is_none(),
        "the process default tightened after the document was built"
    );
    let late = Input::new("late.yaml", nested(6));
    assert!(
        late.place(&first).is_none(),
        "refused under the process default"
    );
    assert_eq!(
        refusal(&six).as_deref(),
        Some("exceeds max_depth (4); raise limits.max_depth in .config/input.toml"),
        "the process default applies"
    );

    let repo = suite.scenario("raised");
    repo.file(
        REPO_FILE,
        indoc! {"
            [limits]
            max_depth = 8
        "},
    );
    assert_eq!(
        use_repo_limits(repo.path()).unwrap(),
        [],
        "a limit at or below the default is not loosened"
    );
    assert_eq!(refusal(&six), None, "the repository beats the process");
    assert!(
        six.place(&first).is_some() && late.place(&first).is_some(),
        "a repository that raises the limit later frees a refused input and a placed one"
    );

    let five = Input::new("six.yaml", nested(6)).limits(depth(5));
    assert_eq!(
        refusal(&five).as_deref(),
        Some("exceeds max_depth (5); raise limits.max_depth in .config/input.toml"),
        "the call beats the repository"
    );

    set_default_limits(Limits {
        max_depth: Some(4),
        max_nodes: Some(20),
        ..Limits::NONE
    });
    let wide = Input::new("wide.yaml", format!("[{}]\n", vec!["1"; 30].join(", ")));
    assert_eq!(
        refusal(&wide).as_deref(),
        Some("exceeds max_nodes (20); raise limits.max_nodes in .config/input.toml"),
        "a field the repository leaves unset falls through to the process"
    );
    assert_eq!(
        refusal(&six),
        None,
        "max_depth still comes from the repository"
    );

    let empty = suite.scenario("no-file");
    use_repo_limits(empty.path()).unwrap();
    assert_eq!(
        refusal(&six).as_deref(),
        Some("exceeds max_depth (4); raise limits.max_depth in .config/input.toml"),
        "a repository without the file overrides nothing"
    );

    a_repository_file_is_held_to_known_fields(&suite);
    a_repository_file_is_read_under_the_process_default(&suite, repo.path(), empty.path(), &six);
}

#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test helper: a failure here is the calling test failing"
)]
fn a_repository_file_is_read_under_the_process_default(
    suite: &Suite,
    repo: &Path,
    empty: &Path,
    six: &Input,
) {
    set_default_limits(Limits::NONE);
    let tight = suite.scenario("tight");
    tight.file(
        REPO_FILE,
        indoc! {"
            [limits]
            max_depth = 1
        "},
    );
    use_repo_limits(tight.path()).unwrap();
    use_repo_limits(repo)
        .expect("a repository file is read under the process default, not the last repository");
    assert_eq!(
        refusal(six),
        None,
        "the second repository replaced the first"
    );
    use_repo_limits(empty).unwrap();

    set_default_limits(depth(1));
    let error = use_repo_limits(tight.path()).unwrap_err().to_string();
    assert!(
        error.ends_with(
            "exceeds max_depth (1); raise max_depth in the tool's process default, \
             which reads .config/input.<ext>"
        ),
        "a limit hit reading the repository file points at the process default: {error}"
    );
    set_default_limits(Limits::NONE);
}

/// `.config/input.<ext>` refuses an unknown field, including the alias ratio
/// switch, works across formats, refuses conflicting files, and reports each
/// limit it raises above the default. Called from the sequence test, because
/// it installs the repository tier.
#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a failure here is the calling test failing"
)]
fn a_repository_file_is_held_to_known_fields(suite: &Suite) {
    let wrong = suite.scenario("unknown");
    wrong.file(
        REPO_FILE,
        indoc! {"
            [limits]
            max_dept = 8
        "},
    );
    let error = use_repo_limits(wrong.path()).unwrap_err().to_string();
    assert!(error.contains("input.toml"), "{error}");
    assert!(error.contains("max_dept"), "{error}");

    let ratio = suite.scenario("ratio-off");
    ratio.file(
        REPO_FILE,
        indoc! {"
            [limits]
            enforce_alias_anchor_ratio = false
        "},
    );
    let error = use_repo_limits(ratio.path()).unwrap_err().to_string();
    assert!(
        error.contains("enforce_alias_anchor_ratio"),
        "the alias ratio cannot be turned off: {error}"
    );

    let loose = suite.scenario("loose");
    loose.file(
        REPO_FILE,
        indoc! {"
            [limits]
            max_depth = 128
            max_nodes = 10
            max_reader_input_bytes = 536870912
            alias_anchor_ratio_multiplier = 1000
        "},
    );
    let loosened = use_repo_limits(loose.path()).unwrap();
    assert_eq!(
        loosened,
        [
            Loosened {
                file: ".config/input.toml".to_owned(),
                field: "max_reader_input_bytes",
                configured: "536870912".to_owned(),
                default: "268435456".to_owned(),
            },
            Loosened {
                file: ".config/input.toml".to_owned(),
                field: "max_depth",
                configured: "128".to_owned(),
                default: "64".to_owned(),
            },
            Loosened {
                file: ".config/input.toml".to_owned(),
                field: "alias_anchor_ratio_multiplier",
                configured: "1000".to_owned(),
                default: "10".to_owned(),
            },
        ],
        "each field above the default is reported, a tighter one is not"
    );
    assert_eq!(
        loosened[1].to_string(),
        ".config/input.toml raises max_depth to 128, above the default 64",
        "expected formatted loosened message"
    );

    let conflict = suite.scenario("conflict");
    conflict.file(
        ".config/input.toml",
        indoc! {"
            [limits]
            max_depth = 8
        "},
    );
    conflict.file(
        ".config/input.yaml",
        indoc! {"
            limits:
              max_depth: 8
        "},
    );
    let error = use_repo_limits(conflict.path()).unwrap_err().to_string();
    assert!(error.contains("multiple config files found"), "{error}");
}
