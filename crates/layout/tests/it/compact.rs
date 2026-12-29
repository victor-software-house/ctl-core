//! Integration tests for height-minimizing `WidthBalance::Compact` table
//! column allocation across Pass 1 and Pass 2.

use std::num::NonZeroU16;

use ctl_layout::{Column, Frame, Table, WidthBalance};
use ctl_text::{Overflow, Text};

use crate::common::{cells, grid_columns, lines, widest};

#[test]
fn compact_balance_minimizes_help_table_height_with_pipe_choices() {
    let build = |balance| {
        Table::new([
            Column::untitled(),
            Column::untitled(),
            Column::untitled(),
            Column::untitled(),
        ])
        .column_floor(0)
        .width_balance(balance)
        .row(cells([
            "-f",
            "--format",
            "[json|terminal|markdown|github|ai|sarif]",
            "Output representation [env: APP_FORMAT]",
        ]))
        .row(cells([
            "-c",
            "--color",
            "[auto|always|never]",
            "Pretty-output colour policy. JSON never contains ANSI [default: auto] [env: APP_COLOR]",
        ]))
        .row(cells([
            "",
            "--no-color",
            "",
            "Force colourless pretty output. Wins over `--color`",
        ]))
        .row(cells([
            "-q",
            "--quiet",
            "",
            "Suppress successful pretty output [env: APP_QUIET]",
        ]))
        .row(cells([
            "",
            "--stream",
            "",
            "Write each record when the command produces it [env: APP_STREAM]",
        ]))
        .row(cells([
            "",
            "--json",
            "",
            "Shorthand for `--format json` [env: APP_JSON]",
        ]))
    };

    let compact = lines(&build(WidthBalance::Compact), 80);
    let widest_first = lines(&build(WidthBalance::WidestFirst), 80);

    assert!(widest(&compact) <= 80, "{compact:?}");
    assert!(
        compact.len() < widest_first.len(),
        "compact ({}) must be shorter than widest-first ({}): {compact:?}",
        compact.len(),
        widest_first.len(),
    );
    assert_eq!(
        compact.len(),
        16,
        "14 content lines + 2 borders: {compact:?}"
    );
    assert_eq!(grid_columns(&compact), [2, 10, 19, 34], "{compact:?}");
    assert!(
        compact.iter().all(|line| !line.contains('\u{200b}')),
        "no invisible break chars: {compact:?}"
    );
}

#[test]
fn compact_balance_matches_global_optimum_on_three_flexible_columns() {
    let build = |balance| {
        Table::new([
            Column::new("flag"),
            Column::new("choices"),
            Column::new("description"),
        ])
        .column_floor(6)
        .width_balance(balance)
        .row(cells([
            "--output-format",
            "[json|terminal|markdown|github|sarif]",
            "Select the structured or human output format for the command",
        ]))
        .row(cells([
            "--color-policy",
            "[auto|always|never]",
            "Control ANSI styling on pretty output; machine formats stay plain",
        ]))
        .row(cells([
            "--stream-mode",
            "[buffered|line]",
            "Emit each record immediately as the command produces it",
        ]))
    };

    let compact = lines(&build(WidthBalance::Compact), 72);
    let widest_first = lines(&build(WidthBalance::WidestFirst), 72);
    let proportional = lines(&build(WidthBalance::Proportional), 72);
    assert!(widest(&compact) <= 72, "{compact:?}");
    assert!(
        compact.len() <= widest_first.len() && compact.len() <= proportional.len(),
        "compact ({}) should be at least as short as widest-first ({}) and proportional ({})",
        compact.len(),
        widest_first.len(),
        proportional.len()
    );
}

#[test]
fn compact_balance_pass_two_shares_space_between_folded_url_and_prose() {
    let url = format!("https://example.test/releases/{}", "a".repeat(30));
    let build = |balance| {
        Table::new([Column::new("id"), Column::new("url"), Column::new("notes")])
            .width_balance(balance)
            .row([
                Text::plain("JOB-1"),
                Text::plain(url.clone()),
                Text::plain("Deploy artifact to production cluster after integration checks pass"),
            ])
            .row([
                Text::plain("JOB-2"),
                Text::plain("https://example.test/short"),
                Text::plain("Verify checksums and publish release notes to the registry index"),
            ])
    };

    let compact = lines(&build(WidthBalance::Compact), 64);
    let widest_first = lines(&build(WidthBalance::WidestFirst), 64);
    assert!(widest(&compact) <= 64, "{compact:?}");
    assert!(
        compact.len() < widest_first.len(),
        "compact Pass 2 ({}) should avoid starving prose beside folded URL ({}): {compact:?}",
        compact.len(),
        widest_first.len(),
    );
}

#[test]
fn compact_balance_distributes_two_ellipsis_columns_evenly() {
    let table = Table::new([
        Column::new("left").overflow(Overflow::Ellipsis),
        Column::new("right").overflow(Overflow::Ellipsis),
    ])
    .frame(Frame::Plain)
    .column_floor(6)
    .row(cells([
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    ]));
    let rendered = lines(&table, 42);
    let right_col = rendered[0].find("right").expect("right header");
    assert_eq!(
        right_col, 22,
        "40 content cells split evenly 20 + 2 gap + 20: {rendered:?}"
    );
}

#[test]
fn compact_balance_treats_equal_non_unit_shares_as_compact() {
    let one = NonZeroU16::new(1).expect("1 is non-zero");
    let two = NonZeroU16::new(2).expect("2 is non-zero");
    let build = |share, balance| {
        Table::new([
            Column::new("flag").share(share),
            Column::new("choices").share(share),
            Column::new("description").share(share),
        ])
        .column_floor(6)
        .width_balance(balance)
        .row(cells([
            "--format",
            "[json|terminal|markdown|github|ai|sarif]",
            "Output representation for the command",
        ]))
        .row(cells([
            "--color",
            "[auto|always|never]",
            "Pretty-output colour policy. JSON never contains ANSI",
        ]))
        .row(cells([
            "--no-color",
            "",
            "Force colourless pretty output. Wins over --color",
        ]))
    };

    let unit = lines(&build(one, WidthBalance::Compact), 66);
    let uniform = lines(&build(two, WidthBalance::Compact), 66);
    let widest_first = lines(&build(one, WidthBalance::WidestFirst), 66);
    assert_eq!(uniform, unit);
    assert!(
        unit.len() < widest_first.len(),
        "compact ({}) should beat widest-first ({}) so uniform-share parity is exercised",
        unit.len(),
        widest_first.len(),
    );
}

#[test]
fn compact_balance_ignores_ties_pinned_by_fixed_multiline_column() {
    let four_lines = ["line"; 4].join("\n");
    let table = Table::new([
        Column::new("fixed"),
        Column::new("a"),
        Column::new("b"),
        Column::new("c"),
    ])
    .frame(Frame::Plain)
    .column_floor(5)
    .row(cells([
        four_lines.as_str(),
        "aaaa bbbb cccc dddd",
        "x",
        "x",
    ]))
    .row(cells([
        "ok",
        "x",
        "one two three four five six",
        "one two three four five six",
    ]));

    let rendered = lines(&table, 42);
    assert!(widest(&rendered) <= 42, "{rendered:?}");
    assert_eq!(
        rendered.len(),
        7,
        "header + 4-line fixed row + 2-line second row: {rendered:?}"
    );
}

#[test]
fn compact_balance_pass_two_folds_only_widest_outlier_keeping_flags_intact() {
    let table = Table::new([
        Column::untitled(),
        Column::untitled(),
        Column::untitled(),
        Column::untitled(),
    ])
    .column_floor(0)
    .row(cells([
        "-c",
        "--config",
        "CONFIG",
        "Path to the configuration file (default: .config/ver.{toml,yaml,yml,jsonc,json})",
    ]))
    .row(cells([
        "",
        "--github-output",
        "GITHUB_OUTPUT",
        "Write release outputs to a GitHub Actions output file",
    ]))
    .row(cells([
        "",
        "--from",
        "REF",
        "Compute the status since this git reference",
    ]));

    let rendered = lines(&table, 80);
    assert!(widest(&rendered) <= 80, "{rendered:?}");
    assert_eq!(grid_columns(&rendered), [2, 15, 13, 37], "{rendered:?}");
    assert_eq!(
        rendered,
        [
            "┌────┬─────────────────┬───────────────┬───────────────────────────────────────┐",
            "│ -c ┆ --config        ┆ CONFIG        ┆ Path to the configuration file        │",
            "│    ┆                 ┆               ┆ (default:                             │",
            "│    ┆                 ┆               ┆ .config/ver.{toml,yaml,yml,jsonc,json │",
            "│    ┆                 ┆               ┆ })                                    │",
            "│    ┆ --github-output ┆ GITHUB_OUTPUT ┆ Write release outputs to a GitHub     │",
            "│    ┆                 ┆               ┆ Actions output file                   │",
            "│    ┆ --from          ┆ REF           ┆ Compute the status since this git     │",
            "│    ┆                 ┆               ┆ reference                             │",
            "└────┴─────────────────┴───────────────┴───────────────────────────────────────┘",
        ]
    );
}

#[test]
fn compact_balance_pass_two_relaxes_tied_widest_columns_symmetrically() {
    let wide_a = "a".repeat(20);
    let wide_b = "b".repeat(20);
    let table = Table::new([Column::new("left"), Column::new("right")])
        .column_floor(4)
        .row(cells([wide_a.as_str(), wide_b.as_str()]))
        .row(cells(["short", wide_b.as_str()]))
        .row(cells(["short", wide_b.as_str()]))
        .row(cells(["short", wide_b.as_str()]));

    // 7 border/padding cells + 39 content cells = 46 total width.
    // Both columns share minimum=20; folding the 1-row left column to 19
    // keeps the 4-row right column unbroken and saves 3 lines over folding
    // right.
    let rendered = lines(&table, 46);
    assert!(widest(&rendered) <= 46, "{rendered:?}");
    assert_eq!(grid_columns(&rendered), [19, 20], "{rendered:?}");
    assert_eq!(
        rendered.len(),
        9,
        "top + header + rule + 2 + 1 + 1 + 1 + bottom: {rendered:?}"
    );
}

#[test]
fn compact_balance_pass_two_counts_all_folded_segments_in_a_cell() {
    let wide = "a".repeat(20);
    let three_wide = format!("{} {} {}", "b".repeat(20), "c".repeat(20), "d".repeat(20));
    let table = Table::new([Column::new("left"), Column::new("right")])
        .column_floor(4)
        .row(cells([wide.as_str(), three_wide.as_str()]))
        .row(cells([wide.as_str(), "ok"]));

    // 7 border/padding cells + 39 content cells = 46 total width.
    // Left folds 2 segments at width 19; right folds 3 segments at width 19.
    // Keeping right unbroken at 20 produces 2 folds instead of 3.
    let rendered = lines(&table, 46);
    assert!(widest(&rendered) <= 46, "{rendered:?}");
    assert_eq!(grid_columns(&rendered), [19, 20], "{rendered:?}");
}

#[test]
fn compact_balance_pass_two_counts_double_width_cjk_cluster_folds() {
    let cjk = "あ".repeat(5);
    let ascii = "b".repeat(10);
    let table = Table::new([Column::untitled(), Column::untitled()])
        .column_floor(2)
        .row(cells([cjk.as_str(), ascii.as_str()]))
        .row(cells([cjk.as_str(), "ok"]));

    // 7 border/padding cells + 10 content cells = 17 total width.
    // Each 5-cluster CJK cell still folds twice at width 5 (2+2+1 clusters)
    // and drops to 1 fold at width 6 (3+2 clusters).
    // Split [6, 4] has 2*1 + 2 = 4 folds (and shorter rows), beating [5, 5]
    // which has 2*2 + 1 = 5 folds.
    let rendered = lines(&table, 17);
    assert!(widest(&rendered) <= 17, "{rendered:?}");
    assert_eq!(grid_columns(&rendered), [6, 4], "{rendered:?}");
}

#[test]
fn compact_balance_pass_two_ignores_hidden_folds_on_inevitably_capped_cells() {
    let inevitably_capped = ["ok", &"a".repeat(50)].join("\n");
    let visible_wide = "b".repeat(20);
    let cap = NonZeroU16::new(2).expect("2 is non-zero");
    let table = Table::new([Column::untitled(), Column::untitled()])
        .column_floor(4)
        .max_cell_lines(Some(cap))
        .row(cells([inevitably_capped.as_str(), visible_wide.as_str()]))
        .row(cells([inevitably_capped.as_str(), "short"]));

    // 7 border/padding cells + 39 content cells = 46 total width.
    // Under max_cell_lines=2, the left column remains capped at every feasible
    // width (50 > 39), so its hidden folds do not compete with the unclipped
    // right column. Keeping right unbroken at 20 wins.
    let rendered = lines(&table, 46);
    assert!(widest(&rendered) <= 46, "{rendered:?}");
    assert_eq!(grid_columns(&rendered), [19, 20], "{rendered:?}");
}

#[test]
fn compact_balance_pass_two_never_clips_a_cell_to_dodge_folds() {
    let left = format!("aaaa bbbb {}", "c".repeat(20));
    let right = format!("{} tail", "b".repeat(20));
    let cap = NonZeroU16::new(3).expect("3 is non-zero");
    let table = Table::new([Column::untitled(), Column::untitled()])
        .column_floor(4)
        .max_cell_lines(Some(cap))
        .row(cells([left.as_str(), right.as_str()]));

    // 7 border/padding cells + 29 content cells = 36 total width.
    // Narrowing left to 4 pushes its folds past max_cell_lines=3 and clips 16
    // characters; ranking unclipping (total_capped) ahead of total_folded
    // chooses [15, 14] (0 clipped, 2 folds, 5 cell lines) so every character
    // stays visible.
    let rendered = lines(&table, 36);
    assert!(widest(&rendered) <= 36, "{rendered:?}");
    assert_eq!(grid_columns(&rendered), [15, 14], "{rendered:?}");
    assert_eq!(
        rendered,
        [
            "┌─────────────────┬────────────────┐",
            "│ aaaa bbbb       ┆ bbbbbbbbbbbbbb │",
            "│ ccccccccccccccc ┆ bbbbbb tail    │",
            "│ ccccc           ┆                │",
            "└─────────────────┴────────────────┘",
        ]
    );
}

#[test]
fn compact_balance_pass_two_minimizes_folded_cells_before_trading_for_height() {
    let table = Table::new([
        Column::untitled(),
        Column::untitled(),
        Column::untitled(),
        Column::untitled(),
    ])
    .column_floor(0)
    .row(cells([
        "-c",
        "--config",
        "CONFIG",
        "Package map. Discovers .config/ver.{toml,yaml,yml,jsonc,json} when omitted [env: VERCTL_CONFIG]",
    ]))
    .row(cells([
        "-s",
        "--skip-assets",
        "",
        "Leave declared assets out of the completeness check, for a workflow that builds none [env: VERCTL_SKIP_ASSETS]",
    ]))
    .row(cells([
        "-W",
        "--allow-workflow-change",
        "",
        "Release even when `.github/workflows/` at HEAD differs from the default branch's tip [env: VERCTL_ALLOW_WORKFLOW_CHANGE]",
    ]))
    .row(cells([
        "",
        "--github-output",
        "PATH",
        "Write staged status for `$GITHUB_OUTPUT` when set [env: VERCTL_GITHUB_OUTPUT]",
    ]))
    .row(cells([
        "",
        "--allow-static-registry-token",
        "",
        "Allow a static `VERCTL_REGISTRY_TOKEN` in CI for non-crates.io registries that do not support OIDC trusted publishing [env: VERCTL_ALLOW_STATIC_REGISTRY_TOKEN]",
    ]))
    .row(cells([
        "",
        "--registry-token-env",
        "REGISTRY_TOKEN_ENV",
        "The variable each publisher reads the registry token from, such as `CARGO_REGISTRY_TOKEN` [default: CARGO_REGISTRY_TOKEN] [env: VERCTL_REGISTRY_TOKEN_ENV]",
    ]));

    let rendered = lines(&table, 80);
    assert!(widest(&rendered) <= 80, "{rendered:?}");
    let cols = grid_columns(&rendered);
    assert_eq!(cols[0], 2, "{rendered:?}");
    assert!(
        cols[1] >= 15,
        "flag column keeps short and medium flags unbroken instead of crushing to 8: {cols:?} {rendered:?}"
    );
    assert_eq!(cols[2], 18, "{rendered:?}");
    assert_eq!(cols.iter().sum::<usize>(), 67, "{cols:?}");
}
