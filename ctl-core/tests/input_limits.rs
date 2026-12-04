//! Input limits: the stated defaults unless overridden, field by field, by
//! the call, then the repository, then the process.
//!
//! The repository and process tiers are global, so every test that sets one
//! runs in this binary's single sequence test, and the other tests set every
//! field they depend on through the call tier.
#![allow(
    missing_docs,
    reason = "an integration test crate has no public API to document"
)]
#![cfg(all(feature = "input", feature = "fixture"))]

use std::fmt::Write as _;
use std::iter;

use ctl_core::fixture::Suite;
use ctl_core::input::{FieldPath, Input, Limits, REPO_FILE, set_default_limits, use_repo_limits};
use serde::de::IgnoredAny;

/// Formats a `limits` block matching [`REPO_FILE`]'s extension (TOML when
/// `input-toml` is enabled, YAML otherwise).
fn repo_limits_text(pairs: &[(&str, &str)]) -> String {
    #[cfg(feature = "input-toml")]
    {
        let mut out = String::new();
        let _ = writeln!(out, "[limits]");
        for (key, value) in pairs {
            let _ = writeln!(out, "{key} = {value}");
        }
        out
    }
    #[cfg(not(feature = "input-toml"))]
    {
        let mut out = String::new();
        let _ = writeln!(out, "limits:");
        for (key, value) in pairs {
            let _ = writeln!(out, "  {key}: {value}");
        }
        out
    }
}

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
        shown.ends_with(&format!(
            "exceeds max_depth (4); raise limits.max_depth in {REPO_FILE}"
        )),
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
        error.problems[0].message.ends_with(&format!(
            "exceeds max_total_replayed_events (1000); \
             raise limits.max_total_replayed_events in {REPO_FILE} \
             (defined at line 1, column 10)"
        )),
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
    // ast-grep-ignore: no-escaped-newline -- TODO(CTC-075)
    let input = Input::new("replay.yaml", "a: &x [1, 2]\nb: [*x, *x, *x]\n").limits(limits);
    let error = input.parse::<IgnoredAny>().unwrap_err();
    assert_eq!(error.problems.len(), 1, "{error}");
    let problem = &error.problems[0];
    assert_eq!(
        (problem.line, problem.column, problem.message.as_str()),
        (
            Some(2),
            Some(5),
            format!(
                "exceeds max_nodes (9); raise limits.max_nodes in {REPO_FILE} \
                 (defined at line 1, column 11)"
            )
            .as_str()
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
        format!(
            "is 18 bytes, which exceeds max_reader_input_bytes (10); \
             raise limits.max_reader_input_bytes in {REPO_FILE}"
        )
    );
}

#[test]
fn the_call_then_the_repository_then_the_process_decide_each_field() {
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
        Some(format!("exceeds max_depth (4); raise limits.max_depth in {REPO_FILE}").as_str()),
        "the process default applies"
    );

    let repo = suite.scenario("raised");
    repo.file(REPO_FILE, repo_limits_text(&[("max_depth", "8")]));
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
    assert!(
        refusal(&five).is_some_and(|message| message.contains("max_depth (5)")),
        "the call beats the repository"
    );

    set_default_limits(Limits {
        max_depth: Some(4),
        max_nodes: Some(20),
        ..Limits::NONE
    });
    let wide = Input::new("wide.yaml", format!("[{}]\n", vec!["1"; 30].join(", ")));
    assert!(
        refusal(&wide).is_some_and(|message| message.contains("max_nodes (20)")),
        "a field the repository leaves unset falls through to the process"
    );
    assert_eq!(
        refusal(&six),
        None,
        "max_depth still comes from the repository"
    );

    let empty = suite.scenario("no-file");
    use_repo_limits(empty.path()).unwrap();
    assert!(
        refusal(&six).is_some_and(|message| message.contains("max_depth (4)")),
        "a repository without the file overrides nothing"
    );

    a_repository_file_is_held_to_known_fields(&suite);

    set_default_limits(Limits::NONE);
    let tight = suite.scenario("tight");
    tight.file(REPO_FILE, repo_limits_text(&[("max_depth", "1")]));
    use_repo_limits(tight.path()).unwrap();
    use_repo_limits(repo.path())
        .expect("a repository file is read under the process default, not the last repository");
    assert_eq!(
        refusal(&six),
        None,
        "the second repository replaced the first"
    );
    use_repo_limits(empty.path()).unwrap();

    set_default_limits(depth(1));
    let error = use_repo_limits(tight.path()).unwrap_err().to_string();
    assert!(
        error.ends_with(&format!(
            "exceeds max_depth (1); raise max_depth in the tool's process default, \
             which reads {REPO_FILE}"
        )),
        "a limit hit reading the repository file points at the process default: {error}"
    );
    set_default_limits(Limits::NONE);
}

/// [`REPO_FILE`] refuses an unknown field, including the alias ratio
/// switch, rejects competing `.config/input.*` files, and reports each limit
/// it raises above serde-saphyr's default.
/// Called from the sequence test, because it installs the repository tier.
#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a failure here is the calling test failing"
)]
fn a_repository_file_is_held_to_known_fields(suite: &Suite) {
    let wrong = suite.scenario("unknown");
    wrong.file(REPO_FILE, repo_limits_text(&[("max_dept", "8")]));
    let error = use_repo_limits(wrong.path()).unwrap_err().to_string();
    assert!(error.contains(REPO_FILE), "{error}");
    assert!(error.contains("max_dept"), "{error}");

    let ratio = suite.scenario("ratio-off");
    ratio.file(
        REPO_FILE,
        repo_limits_text(&[("enforce_alias_anchor_ratio", "false")]),
    );
    let error = use_repo_limits(ratio.path()).unwrap_err().to_string();
    assert!(
        error.contains("enforce_alias_anchor_ratio"),
        "the alias ratio cannot be turned off: {error}"
    );

    let ambiguous = suite.scenario("ambiguous");
    ambiguous.file(".config/input.yaml", "limits: {}");
    ambiguous.file(".config/input.yml", "limits: {}");
    let error = use_repo_limits(ambiguous.path()).unwrap_err().to_string();
    assert!(
        error.contains("ambiguous configuration"),
        "competing repository limit files must fail: {error}"
    );

    let loose = suite.scenario("loose");
    loose.file(
        REPO_FILE,
        repo_limits_text(&[
            ("max_depth", "128"),
            ("max_nodes", "10"),
            ("max_reader_input_bytes", "536870912"),
            ("alias_anchor_ratio_multiplier", "1000"),
        ]),
    );
    let loosened = use_repo_limits(loose.path()).unwrap();
    let entries: Vec<(&str, &str, &str, &str)> = loosened
        .iter()
        .map(|item| {
            (
                item.file.as_str(),
                item.field,
                item.value.as_str(),
                item.default.as_str(),
            )
        })
        .collect();
    assert_eq!(
        entries,
        [
            (
                REPO_FILE,
                "max_reader_input_bytes",
                "536870912",
                "268435456"
            ),
            (REPO_FILE, "max_depth", "128", "64"),
            (REPO_FILE, "alias_anchor_ratio_multiplier", "1000", "10"),
        ],
        "each field above the default is reported, a tighter one is not"
    );
    assert_eq!(
        loosened[1].to_string(),
        format!("{REPO_FILE} raises max_depth to 128, above the default 64"),
        "expected formatted loosened message"
    );

    let replay = suite.scenario("replay");
    replay.file(
        REPO_FILE,
        repo_limits_text(&[("max_total_replayed_events", "2000000")]),
    );
    let replay_loosened = use_repo_limits(replay.path()).unwrap();
    assert_eq!(
        replay_loosened.len(),
        1,
        "only the raised replay limit is reported"
    );
    assert_eq!(
        (
            replay_loosened[0].file.as_str(),
            replay_loosened[0].field,
            replay_loosened[0].value.as_str(),
            replay_loosened[0].default.as_str(),
        ),
        (REPO_FILE, "max_total_replayed_events", "2000000", "1000000"),
        "a raised replay limit is reported against serde-saphyr's default"
    );
}
