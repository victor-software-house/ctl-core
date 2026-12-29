//! One test per scenario of the `layout` spec, in the spec's order.

use std::iter;

use ctl_layout::{
    Column, Definitions, Fallback, Frame, Indent, Record, RowSeparation, Rule, Stack, Table,
};
use ctl_text::{Context, Measurement, Overflow, Renderable, Text};
use rstest::rstest;

use crate::common::{cells, flags, ledger, lines, paths, queue, releases, widest};

#[test]
fn a_record_measures_its_widest_line_as_key_two_spaces_and_value() {
    let measurement = ledger().measure(&Context::new(80));
    assert_eq!(measurement.maximum(), 18);
    assert_eq!(measurement.minimum(), 6 + 2 + 10);
}

#[test]
fn a_widget_draws_no_line_wider_than_its_width_but_a_kept_word() {
    let url = "https://example.test/releases/tag/pkg@1.2.3";
    let record = Record::new().row(Text::plain("release"), Text::plain(url));
    let rendered = lines(&record, 30);
    let wide: Vec<&String> = rendered
        .iter()
        .filter(|line| ctl_text::text_width(line) > 30)
        .collect();
    assert_eq!(wide.len(), 1, "{rendered:?}");
    assert!(wide[0].ends_with(url), "{wide:?}");
}

#[test]
fn a_table_that_fits_takes_its_natural_widths() {
    let table = queue(Frame::HeaderRule, RowSeparation::None);
    let rendered = lines(&table, 80);
    assert_eq!(widest(&rendered), 50, "{rendered:?}");
    assert_eq!(table.measure(&Context::new(80)).maximum(), 50);
}

#[test]
fn a_table_shrinks_its_widest_wrappable_column_first() {
    let title = format!("{} abcdef", ["abcdefg"; 8].join(" "));
    assert_eq!(ctl_text::text_width(&title), 70);
    let table = Table::new([Column::new("id"), Column::new("title")])
        .row([Text::plain("QCTL-014"), Text::plain(title)]);
    let rendered = lines(&table, 40);
    assert!(widest(&rendered) <= 40, "{rendered:?}");
    assert!(rendered[1].starts_with("│ id       ┆ "), "{rendered:?}");
    assert!(rendered[3].starts_with("│ QCTL-014 ┆ "), "{rendered:?}");
    assert!(rendered.len() > 6, "the title wraps: {rendered:?}");
}

#[test]
fn a_wrapped_column_narrows_to_its_widest_line() {
    let title = format!("{} abcdef", ["abcdefg"; 8].join(" "));
    let table = Table::new([Column::new("id"), Column::new("title")])
        .row([Text::plain("QCTL-014"), Text::plain(title)]);
    let rendered = lines(&table, 40);
    assert_eq!(widest(&rendered), 38, "{rendered:?}");
    assert!(
        rendered[3].ends_with("┆ abcdefg abcdefg abcdefg │"),
        "{rendered:?}"
    );
}

#[test]
fn ellipsis_columns_give_way_before_a_word_breaks() {
    let rendered = lines(&paths().frame(Frame::Plain), 40);
    assert_eq!(
        rendered,
        [
            format!("{:<30}  title", "path"),
            "crates/ctl-core/src/renders.rs  Let a l…".to_owned(),
            "crates/ctl-text/src/wrap.rs     ok".to_owned(),
        ]
    );
}

#[test]
fn a_grid_folds_a_path_before_an_ellipsis_column_goes_below_its_floor() {
    let rendered = lines(&paths(), 40);
    assert_eq!(widest(&rendered), 40, "{rendered:?}");
    let has_full_path = rendered
        .iter()
        .any(|line| line.contains("crates/ctl-core/src/renders.rs"));
    let has_ellipsis = rendered.iter().any(|line| line.contains('…'));
    let title_width = grid_columns(&rendered)[1];
    assert_eq!(
        (has_full_path, has_ellipsis, title_width >= 8),
        (false, true, true),
        "path should fold while title keeps at least 8 cells: {rendered:?}"
    );
}

#[test]
fn a_framed_table_folds_instead_of_overflowing() {
    let rendered = lines(&releases(), 40);
    assert!(widest(&rendered) <= 40, "{rendered:?}");
    let url = format!("https://example.test/{}", "a".repeat(39));
    assert!(
        !rendered.iter().any(|line| line.contains(&url)),
        "{rendered:?}"
    );
}

#[test]
fn an_unframed_table_keeps_a_word_whole() {
    let table = releases().frame(Frame::Plain);
    let rendered = lines(&table, 40);
    let url = format!("https://example.test/{}", "a".repeat(39));
    assert!(
        rendered.iter().any(|line| line.contains(&url)),
        "{rendered:?}"
    );
}

#[test]
fn a_numeric_column_aligns_right() {
    let table = Table::new([Column::new("name"), Column::new("age").numeric()])
        .frame(Frame::Plain)
        .row(cells(["a", "3"]))
        .row(cells(["b", "120"]));
    let rendered = lines(&table, 80);
    assert_eq!(rendered, ["name  age", "a       3", "b     120"]);
}

#[test]
fn definitions_put_labels_over_an_indented_description() {
    let definitions = Definitions::new().entry(["-f", "--format"], ["Output representation"]);
    assert_eq!(
        lines(&definitions, 40),
        ["  -f --format", "    Output representation"]
    );
}

#[test]
fn a_breakpoint_draws_its_narrow_widget_below_the_threshold() {
    assert_eq!(lines(&flags(), 63)[0], "  -f --format");
}

#[test]
fn a_breakpoint_draws_its_wide_widget_at_the_threshold() {
    assert_eq!(
        lines(&flags(), 64)[0],
        "-f  --format  Output representation"
    );
}

#[test]
fn a_breakpoint_measures_the_widget_that_applies() {
    let narrow = flags().measure(&Context::new(63));
    let wide = flags().measure(&Context::new(64));
    assert_eq!(narrow.maximum(), 4 + 24);
    assert_eq!(wide.maximum(), 2 + 2 + 8 + 2 + 24);
}

#[test]
fn definition_labels_wrap_and_keep_their_indent() {
    let definitions = Definitions::new().entry(["one two three four five"], ["description"]);
    assert_eq!(
        lines(&definitions, 14),
        ["  one two", "  three four", "  five", "    description"]
    );
}

#[test]
fn a_rule_fills_the_width_and_a_title_sits_at_its_left() {
    assert_eq!(lines(&Rule::new(), 5), ["─────"]);
    assert_eq!(
        lines(&Rule::titled(Text::plain("Title")), 20),
        ["── Title ───────────"]
    );
}

#[test]
fn a_rule_title_that_does_not_fit_ends_in_an_ellipsis() {
    assert_eq!(
        lines(&Rule::titled(Text::plain("A very long title")), 12),
        ["── A very …"]
    );
}

#[test]
fn a_stack_puts_widgets_one_above_the_other_with_the_spacing_between() {
    let stack = Stack::new()
        .spacing(1)
        .push(Rule::new())
        .push(Text::plain("text").overflow(Overflow::Fold))
        .push(Text::new())
        .push(Text::plain("\n"));
    assert_eq!(lines(&stack, 6), ["──────", "", "text"]);
}

#[test]
fn a_stack_and_an_indent_can_borrow_their_children() {
    let rule = Rule::new();
    let stack = Stack::new().push(&rule);
    let indent = Indent::new(1, &rule);
    assert_eq!(lines(&stack, 5), ["─────"]);
    assert_eq!(lines(&indent, 5), [" ────"]);
    assert_eq!(lines(&rule, 5), ["─────"]);
}

#[rstest]
fn an_empty_table_draws_nothing_and_measures_zero_in_every_frame(
    #[values(Frame::Grid, Frame::HeaderRule, Frame::Plain)] frame: Frame,
) {
    let table = Table::new([Column::untitled(), Column::untitled()]).frame(frame);
    assert!(lines(&table, 80).is_empty(), "{frame:?}");
    assert_eq!(
        table.measure(&Context::new(80)),
        Measurement::exact(0),
        "{frame:?}"
    );
}

#[test]
fn a_row_of_empty_cells_still_draws_one_blank_line() {
    let table = Table::new([Column::untitled(), Column::untitled()])
        .frame(Frame::Plain)
        .row(cells(["a", "b"]))
        .row(cells(["", ""]))
        .row(cells(["c", "d"]));
    assert_eq!(lines(&table, 80), ["a  b", "", "c  d"]);
}

#[test]
fn a_row_takes_str_string_and_text_cells() {
    let table = Table::new([Column::new("a"), Column::new(String::from("b"))])
        .frame(Frame::Plain)
        .row(["1", "2"])
        .row([String::from("3"), String::from("4")])
        .row([Text::plain("5"), Text::plain("6")]);
    assert_eq!(lines(&table, 80), ["a  b", "1  2", "3  4", "5  6"]);
}

#[test]
fn an_indent_moves_its_child_right_and_narrows_it() {
    let indent = Indent::new(2, Text::plain("one two three"));
    assert_eq!(lines(&indent, 9), ["  one two", "  three"]);
    assert_eq!(indent.measure(&Context::new(9)).maximum(), 15);
}

/// Six columns of 30-cell values under 4-cell headers.
fn six_paths() -> Table {
    let value = "x".repeat(30);
    Table::new((1..=6).map(|index| Column::new(format!("col{index}"))))
        .row(iter::repeat_n(value.as_str(), 6))
}

/// The content width of each column of a grid, read from its top rule.
fn grid_columns(rendered: &[String]) -> Vec<usize> {
    rendered[0]
        .trim_matches(['┌', '┐'])
        .split('┬')
        .map(|segment| segment.chars().count() - 2)
        .collect()
}

#[test]
fn a_wide_list_keeps_every_column_at_its_floor_or_more() {
    let rendered = lines(&six_paths(), 80);
    assert!(widest(&rendered) <= 80, "{rendered:?}");
    let columns = grid_columns(&rendered);
    assert_eq!(columns.len(), 6, "{rendered:?}");
    assert!(columns.iter().all(|width| *width >= 8), "{columns:?}");
}

#[test]
fn six_wide_columns_do_not_fit_at_40_and_run_past_it_at_their_floors() {
    let table = six_paths();
    assert!(!table.fits(&Context::new(40)));
    let rendered = lines(&table, 40);
    assert_eq!(grid_columns(&rendered), [8; 6], "{rendered:?}");
    assert_eq!(widest(&rendered), 19 + 6 * 8, "{rendered:?}");
}

#[test]
fn a_fallback_stacks_the_table_that_does_not_fit() {
    let table = six_paths();
    let stacked = Definitions::new().entry(["col1"], ["x"]);
    let fallback = Fallback::new(&stacked, &table);
    assert_eq!(lines(&fallback, 40), ["  col1", "    x"]);
    assert_eq!(
        fallback.measure(&Context::new(40)),
        stacked.measure(&Context::new(40))
    );
    assert_eq!(lines(&fallback, 200), lines(&table, 200));
    assert_eq!(
        fallback.measure(&Context::new(200)),
        table.measure(&Context::new(200))
    );
}

#[test]
fn a_short_column_keeps_its_width() {
    let table = Table::new([Column::new("n"), Column::new("title")])
        .row([Text::plain("abc"), Text::plain("x".repeat(60))]);
    let rendered = lines(&table, 30);
    assert!(widest(&rendered) <= 30, "{rendered:?}");
    assert_eq!(grid_columns(&rendered)[0], 3, "{rendered:?}");
}

#[test]
fn a_column_that_wraps_at_its_floor_is_not_narrowed_below_it() {
    let table = Table::new([Column::new("a"), Column::new("b")])
        .frame(Frame::Plain)
        .row(cells(["abc def ghi jkl", "x"]));
    assert_eq!(lines(&table, 11), ["a         b", "abc def   x", "ghi jkl"]);
}

#[test]
fn a_header_wider_than_the_floor_never_wraps_mid_word() {
    let table = Table::new([Column::new("a-long-header"), Column::new("b")])
        .frame(Frame::Plain)
        .row(cells(["aa bb cc dd ee ff gg hh ii jj", "y"]));
    let rendered = lines(&table, 16);
    assert_eq!(rendered[0], "a-long-header  b", "{rendered:?}");
}

#[test]
fn a_floor_of_zero_lets_an_ellipsis_column_narrow_to_one_cell() {
    let table = paths().frame(Frame::Plain).column_floor(0);
    let rendered = lines(&table, 33);
    assert_eq!(
        rendered[1], "crates/ctl-core/src/renders.rs  …",
        "{rendered:?}"
    );
}

#[test]
fn proportional_balance_and_column_shares_shape_narrow_tables() {
    use std::num::NonZeroU16;

    use ctl_layout::WidthBalance;

    let one = NonZeroU16::new(1).expect("1 is non-zero");
    let three = NonZeroU16::new(3).expect("3 is non-zero");

    let weighted = Table::new([
        Column::new("left").share(one),
        Column::new("right").share(three),
    ])
    .frame(Frame::Plain)
    .column_floor(4)
    .row(cells([
        "alpha beta gamma delta epsilon",
        "one two three four five six seven eight nine ten",
    ]));
    let weighted_lines = lines(&weighted, 42);
    let left_col_end = weighted_lines[0].find("right").expect("right header");
    assert_eq!(
        left_col_end, 12,
        "1:3 share at 40 content cells gives left 10 + 2 gap: {weighted_lines:?}"
    );

    let proportional = Table::new([Column::new("mid"), Column::new("long")])
        .frame(Frame::Plain)
        .column_floor(4)
        .width_balance(WidthBalance::Proportional)
        .row(cells([
            "word1 word2 word3 word4",
            "alpha1 alpha2 alpha3 alpha4 alpha5 alpha6 alpha7 alpha8",
        ]));
    let widest_first = Table::new([Column::new("mid"), Column::new("long")])
        .frame(Frame::Plain)
        .column_floor(4)
        .width_balance(WidthBalance::WidestFirst)
        .row(cells([
            "word1 word2 word3 word4",
            "alpha1 alpha2 alpha3 alpha4 alpha5 alpha6 alpha7 alpha8",
        ]));
    let prop_lines = lines(&proportional, 40);
    let widest_lines = lines(&widest_first, 40);
    assert!(
        prop_lines[0].find("long").expect("prop long")
            < widest_lines[0].find("long").expect("widest long"),
        "proportional trims mid so long keeps more space: prop={prop_lines:?}, widest={widest_lines:?}"
    );
}

#[test]
fn max_cell_lines_caps_body_cells_with_ellipsis_and_keeps_headers_intact() {
    use std::num::NonZeroU16;

    let two = NonZeroU16::new(2).expect("2 is non-zero");
    let table = Table::new([Column::new("header one two three"), Column::new("body")])
        .frame(Frame::Plain)
        .column_floor(4)
        .max_cell_lines(Some(two))
        .row(cells([
            "id",
            "alpha beta gamma delta epsilon zeta eta theta",
        ]));
    let rendered = lines(&table, 28);
    assert_eq!(
        rendered,
        [
            "header one two three  body",
            "id                    alpha",
            "                      beta…",
        ]
    );
}

#[test]
fn max_cell_lines_truncates_exact_width_final_line_and_preserves_short_cells() {
    use std::num::NonZeroU16;

    use ctl_layout::ctl_text::{Link, Style, Text};

    let one = NonZeroU16::new(1).expect("1 is non-zero");
    let link = Link::new("https://example.test/doc").expect("valid link");
    let linked = Text::linked("abcd efgh ijkl", Style::new().bold(), link.clone());
    let table = Table::new([Column::new("k"), Column::new("v")])
        .frame(Frame::Plain)
        .column_floor(4)
        .max_cell_lines(Some(one))
        .row([Text::plain("short"), linked])
        .row([Text::plain("ok"), Text::plain("tiny")]);
    let rendered = table.render(&Context::new(11));
    let strings: Vec<String> = rendered.iter().map(ToString::to_string).collect();
    assert_eq!(strings, ["k      v", "short  abc…", "ok     tiny"]);
    let ellipsis_span = rendered[1]
        .spans()
        .last()
        .expect("truncated row has last span");
    assert_eq!(ellipsis_span.link(), Some(&link));
    assert_eq!(ellipsis_span.style(), Style::new().bold());
}

#[test]
fn compact_balance_minimizes_help_table_height_with_pipe_choices() {
    use ctl_layout::WidthBalance;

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
    use ctl_layout::WidthBalance;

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
    use ctl_layout::WidthBalance;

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
    use std::num::NonZeroU16;

    use ctl_layout::WidthBalance;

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
