use std::num::NonZeroU16;

use ctl_text::Style;
use ctl_text::anstyle::Effects;
use indoc::{formatdoc, indoc};

use super::{Frame, RecordStyle, RenderOptions, RowSeparation, TableFit, WidthBalance};
use crate::color::ColorMode;
use crate::document::{
    CodeBlock, Column, Document, Fields, List, ListEntry, Notice, NoticeLevel, Role, Section,
    Table, Text,
};
use crate::theme::Theme;

#[cfg(any(feature = "view", feature = "help"))]
#[test]
fn automatic_width_policy_is_explicit_and_overridable() {
    let defaults = RenderOptions::new(ColorMode::Never);
    assert_eq!(super::DEFAULT_COLUMN_BUFFER, 2);
    assert_eq!(defaults.automatic_width_buffer, None);
    assert_eq!(
        defaults.minimum_automatic_width,
        super::DEFAULT_MINIMUM_AUTOMATIC_WIDTH
    );

    let configured = defaults
        .automatic_width_buffer(0)
        .automatic_width_buffer_envs(&["APP_COLUMNS_BUFFER", "LEGACY_BUFFER"])
        .minimum_automatic_width(8);
    assert_eq!(configured.automatic_width_buffer, Some(0));
    assert_eq!(
        configured.automatic_width_buffer_envs,
        ["APP_COLUMNS_BUFFER", "LEGACY_BUFFER"]
    );
    assert_eq!(configured.minimum_automatic_width, 8);
}

#[cfg(any(feature = "view", feature = "help"))]
#[test]
fn explicit_width_ignores_the_automatic_buffer() {
    let document = Document::new().paragraph("one two three four five six");
    let exact = document.render(RenderOptions::new(ColorMode::Never).width(16));
    let buffered = document.render(
        RenderOptions::new(ColorMode::Never)
            .width(16)
            .automatic_width_buffer(8),
    );
    assert_eq!(buffered, exact);
}

#[test]
fn colorless_document_is_deterministic() {
    let document = Document::new()
        .heading("status")
        .fields(Fields::new().row("pending", Text::plain("2")))
        .notice(Notice::new(NoticeLevel::Warning, "one stale row"));
    let rendered = document.render(RenderOptions::new(ColorMode::Never).width(60));
    let expected = indoc! {"
        status

        pending  2

        warning · one stale row
    "};
    assert_eq!(rendered, expected);
    assert!(!rendered.contains('\u{1b}'));
}

fn queue() -> Table {
    Table::new(["id", "title"])
        .rows([
            ("task-014", "Let a ledger declare row separation"),
            ("task-015", "Write a ledger atomically"),
            ("task-016", "Name the next startable row"),
        ])
        .build()
}

#[test]
fn borderless_record_right_aligns_keys() {
    let rendered = Document::new()
        .fields(
            Fields::new()
                .row("ledger", Text::plain("tasks.yaml"))
                .row("active", Text::plain("task-014")),
        )
        .render(
            RenderOptions::new(ColorMode::Never)
                .width(80)
                .record_style(RecordStyle::KeysRight),
        );
    let expected = indoc! {"
        ledger  tasks.yaml
        active  task-014
    "};
    assert_eq!(rendered, expected);
}

#[test]
fn left_aligned_record_pads_short_keys_on_the_right() {
    let rendered = Document::new()
        .fields(
            Fields::new()
                .row("id", Text::plain("task-014"))
                .row("outcome", Text::plain("done")),
        )
        .render(
            RenderOptions::new(ColorMode::Never)
                .width(80)
                .record_style(RecordStyle::KeysLeft),
        );
    let expected = indoc! {"
        id       task-014
        outcome  done
    "};
    assert_eq!(rendered, expected);
}

#[test]
fn header_rule_draws_one_rule_and_no_verticals() {
    let rendered = Document::new().table(queue()).render(
        RenderOptions::new(ColorMode::Never)
            .width(80)
            .frame(Frame::HeaderRule),
    );
    let rules = rendered
        .lines()
        .filter(|line| line.starts_with('─'))
        .count();
    assert_eq!(rules, 1, "{rendered}");
    assert_eq!(
        rendered.lines().nth(1).map(|line| line.starts_with('─')),
        Some(true)
    );
    assert!(!rendered.contains(['│', '┆', '┌', '└']), "{rendered}");
}

fn render_plain_queue(separation: RowSeparation) -> String {
    Document::new().table(queue()).render(
        RenderOptions::new(ColorMode::Never)
            .width(80)
            .frame(Frame::Plain)
            .row_separation(separation),
    )
}

#[test]
fn rule_separation_draws_a_rule_between_rows() {
    let rendered = render_plain_queue(RowSeparation::Rule);
    let lines = rendered.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 6, "{rendered}");
    assert!(
        lines[2].starts_with('─') && lines[4].starts_with('─'),
        "{rendered}"
    );
}

#[test]
fn blank_separation_leaves_one_empty_line_between_rows() {
    let rendered = render_plain_queue(RowSeparation::Blank);
    let lines = rendered.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 6, "{rendered}");
    assert!(lines[2].is_empty() && lines[4].is_empty(), "{rendered}");
}

#[test]
fn defaults_are_the_operator_picks() {
    let options = RenderOptions::new(ColorMode::Never);
    assert_eq!(options.resolved_record_style(), RecordStyle::KeysRight);
    assert_eq!(options.resolved_frame(), Frame::Grid);
    assert_eq!(options.resolved_row_separation(), RowSeparation::None);
    assert_eq!(options.fallback_width, Some(80));
    assert_eq!(options.fallback_width(None).fallback_width, None);
}

fn operator_env(name: &str) -> Option<String> {
    match name {
        "CTL_CORE_RECORD_STYLE" => Some("boxed"),
        "CTL_CORE_LIST_STYLE" => Some("header-rule"),
        "CTL_CORE_ROW_SEPARATION" => Some("blank"),
        _ => None,
    }
    .map(str::to_owned)
}

#[test]
fn the_environment_picks_each_style_the_owner_left_open() {
    let open = RenderOptions::new(ColorMode::Never);
    assert_eq!(open.record_style_with(operator_env), RecordStyle::Boxed);
    assert_eq!(open.frame_with(operator_env), Frame::HeaderRule);
    assert_eq!(open.row_separation_with(operator_env), RowSeparation::Blank);

    let owned = open
        .record_style(RecordStyle::KeysLeft)
        .frame(Frame::Plain)
        .row_separation(RowSeparation::Rule);
    assert_eq!(owned.record_style_with(operator_env), RecordStyle::KeysLeft);
    assert_eq!(owned.frame_with(operator_env), Frame::Plain);
    assert_eq!(owned.row_separation_with(operator_env), RowSeparation::Rule);
}

#[test]
fn style_env_names_can_be_replaced_or_disabled() {
    let aliased = |name: &str| (name == "TOY_RECORD").then(|| "keys-left".to_owned());
    let replaced = RenderOptions::new(ColorMode::Never)
        .record_style_envs(&["TOY_RECORD", "CTL_CORE_RECORD_STYLE"]);
    assert_eq!(replaced.record_style_with(aliased), RecordStyle::KeysLeft);

    let disabled = RenderOptions::new(ColorMode::Never)
        .record_style_envs(&[])
        .frame_envs(&[])
        .row_separation_envs(&[]);
    assert_eq!(
        disabled.record_style_with(operator_env),
        RecordStyle::KeysRight
    );
    assert_eq!(disabled.frame_with(operator_env), Frame::Grid);
    assert_eq!(
        disabled.row_separation_with(operator_env),
        RowSeparation::None
    );
}

#[cfg(feature = "app")]
#[test]
fn an_unknown_style_value_is_ignored_and_the_warning_names_the_choices() {
    let typo = |name: &str| (name == "CTL_CORE_RECORD_STYLE").then(|| "boxy".to_owned());
    let options = RenderOptions::new(ColorMode::Never);
    assert_eq!(options.record_style_with(typo), RecordStyle::KeysRight);
    assert_eq!(
        options.style_env_warnings(typo),
        ["CTL_CORE_RECORD_STYLE=boxy is ignored; use one of keys-right, keys-left, boxed"]
    );
    assert_eq!(
        options
            .record_style(RecordStyle::Boxed)
            .style_env_warnings(typo),
        Vec::<String>::new()
    );
}

#[test]
fn colored_document_has_ansi() {
    let document = Document::new().heading("status");
    let rendered = document.render(RenderOptions::new(ColorMode::Always).width(60));
    assert!(rendered.contains('\u{1b}'));
}

#[test]
fn a_notice_separator_takes_the_plain_style() {
    let underline = Style::new().effects(Effects::UNDERLINE);
    let theme = Theme::new().style(Role::Plain, underline);
    let rendered = Document::new()
        .notice(Notice::new(NoticeLevel::Warning, "one stale row"))
        .render(RenderOptions::new(ColorMode::Always).theme(theme).width(60));
    assert!(rendered.contains("\u{1b}[4m · "), "{rendered}");
}

#[test]
fn ids_are_bold_without_a_colour() {
    let table = Table::new([Column::id("id"), Column::text("title")]).row(("task-014", "Title"));
    let rendered = Document::new()
        .table(table)
        .paragraph(Text::new().id("task-015"))
        .render(RenderOptions::new(ColorMode::Always).width(60));
    let missing: Vec<_> = ["\u{1b}[1mtask-014\u{1b}[0m", "\u{1b}[1mtask-015\u{1b}[0m"]
        .into_iter()
        .filter(|needle| !rendered.contains(needle))
        .collect();
    assert!(missing.is_empty(), "missing {missing:?} in {rendered}");
}

#[test]
fn headings_wrap_to_the_width() {
    let rendered = Document::new()
        .heading("task-001  a title that runs past the line")
        .section(Section::new(
            "a section title that also runs long",
            Document::new(),
        ))
        .render(RenderOptions::new(ColorMode::Never).width(20));
    assert!(rendered.lines().count() > 2, "{rendered}");
    assert!(
        rendered.lines().all(|line| line.chars().count() <= 20),
        "{rendered}"
    );
}

#[test]
fn long_words_run_past_the_width_instead_of_splitting() {
    let url = "https://example.test/releases/tag/pkg@1.2.3";
    let rendered = Document::new()
        .fields(Fields::new().row("release", Text::plain(url)))
        .paragraph(Text::plain(format!("see {url}")))
        .render(RenderOptions::new(ColorMode::Always).width(30));
    assert_eq!(rendered.matches(url).count(), 2, "{rendered}");
}

#[test]
fn narrow_table_stacks() {
    let table = Table::headless([Column::untitled(), Column::untitled(), Column::untitled()])
        .stacked_below(64, 2)
        .row(("-f", "--format", "Output representation"));
    let rendered = Document::new()
        .table(table)
        .render(RenderOptions::new(ColorMode::Never).width(40));
    let expected = formatdoc! {"
        {label}-f --format
        {description}Output representation
        ",
        label = "  ",
        description = "    ",
    };
    assert_eq!(rendered, expected);
}

#[test]
fn verbatim_text_ignores_explicit_width() {
    let source = indoc! {"
        ```text
        this line stays longer than five
        ```
    "};
    let rendered = Document::new()
        .verbatim(source)
        .render(RenderOptions::new(ColorMode::Never).width(5));
    assert_eq!(rendered, source);
}

#[test]
fn verbatim_text_removes_terminal_bidi_and_line_controls() {
    let rendered = Document::new()
        .verbatim("\u{1b}]52;clipboard\u{7}\u{202e}\u{2028}\u{2029}\tvalue")
        .render(RenderOptions::new(ColorMode::Never).width(5));
    assert_eq!(rendered, "]52;clipboard   value\n");
}

#[test]
fn verbatim_text_preserves_other_unicode_formatting() {
    let source = "\u{600}\u{6dd}\u{70f}\u{110bd}\u{200b}\u{2060}\u{feff}\u{fff9}\u{1d173}\u{e0001}\u{200c}\u{200d}\u{ad}";
    let rendered = Document::new()
        .verbatim(source)
        .render(RenderOptions::new(ColorMode::Never).width(5));
    assert_eq!(rendered, format!("{source}\n"));
}

#[test]
fn wrapped_stacked_labels_keep_indentation() {
    let table = Table::headless([Column::untitled(), Column::untitled()])
        .stacked_below(64, 1)
        .row(("one two three four five", "description"));
    let rendered = Document::new()
        .table(table)
        .render(RenderOptions::new(ColorMode::Never).width(14));
    let expected = formatdoc! {"
        {label}one two
        {label}three four
        {label}five
        {description}description
        ",
        label = "  ",
        description = "    ",
    };
    assert_eq!(rendered, expected);
}

fn variable<'a>(name: &'a str, value: &'a str) -> impl Fn(&str) -> Option<String> + 'a {
    move |asked| (asked == name).then(|| value.to_owned())
}

#[test]
fn the_environment_picks_the_column_floor_the_owner_left_open() {
    let open = RenderOptions::new(ColorMode::Never);
    let twelve = variable("CTL_CORE_COLUMN_FLOOR", "12");
    assert_eq!(open.column_floor_with(|_| None), 8);
    assert_eq!(open.column_floor_with(&twelve), 12);
    assert_eq!(open.column_floor(5).column_floor_with(&twelve), 5);
    assert_eq!(open.column_floor(0).column_floor_with(&twelve), 0);
    assert_eq!(open.column_floor_envs(&[]).column_floor_with(&twelve), 8);
    let aliased = variable("TOY_FLOOR", "3");
    assert_eq!(
        open.column_floor_envs(&["TOY_FLOOR", "CTL_CORE_COLUMN_FLOOR"])
            .column_floor_with(aliased),
        3
    );
}

#[test]
fn the_environment_picks_the_table_fit_the_owner_left_open() {
    let open = RenderOptions::new(ColorMode::Never);
    let wrap = variable("CTL_CORE_TABLE_FIT", "wrap");
    assert_eq!(open.table_fit_with(|_| None), TableFit::Stack);
    assert_eq!(open.table_fit_with(&wrap), TableFit::Wrap);
    assert_eq!(
        open.table_fit(TableFit::Stack).table_fit_with(&wrap),
        TableFit::Stack
    );
    assert_eq!(
        open.table_fit_envs(&[]).table_fit_with(&wrap),
        TableFit::Stack
    );
}

#[cfg(feature = "app")]
#[test]
fn an_unaccepted_floor_or_fit_is_ignored_and_the_warning_names_the_variable() {
    let typos = |name: &str| match name {
        "CTL_CORE_COLUMN_FLOOR" => Some("wide".to_owned()),
        "CTL_CORE_TABLE_FIT" => Some("fold".to_owned()),
        _ => None,
    };
    let options = RenderOptions::new(ColorMode::Never);
    assert_eq!(options.column_floor_with(typos), 8);
    assert_eq!(options.table_fit_with(typos), TableFit::Stack);
    assert_eq!(
        options.style_env_warnings(typos),
        [
            "CTL_CORE_COLUMN_FLOOR=wide is ignored; use a whole number of cells",
            "CTL_CORE_TABLE_FIT=fold is ignored; use one of stack, wrap",
        ]
    );
    assert_eq!(
        options
            .column_floor(8)
            .table_fit(TableFit::Wrap)
            .style_env_warnings(typos),
        Vec::<String>::new()
    );
    let negative = variable("CTL_CORE_COLUMN_FLOOR", "-1");
    assert_eq!(options.style_env_warnings(negative).len(), 1);
}

#[test]
fn the_environment_picks_balance_shares_and_max_cell_lines() {
    static STATIC_SHARES: [NonZeroU16; 2] =
        [NonZeroU16::new(2).unwrap(), NonZeroU16::new(1).unwrap()];
    let one = NonZeroU16::new(1).expect("1 is non-zero");
    let two = NonZeroU16::new(2).expect("2 is non-zero");
    let three = NonZeroU16::new(3).expect("3 is non-zero");

    let open = RenderOptions::new(ColorMode::Never);
    let prop = variable("CTL_CORE_TABLE_BALANCE", "proportional");
    assert_eq!(open.table_balance_with(|_| None), WidthBalance::WidestFirst);
    assert_eq!(open.table_balance_with(&prop), WidthBalance::Proportional);
    assert_eq!(
        open.table_balance(WidthBalance::WidestFirst)
            .table_balance_with(&prop),
        WidthBalance::WidestFirst
    );
    assert_eq!(
        open.table_balance_envs(&[]).table_balance_with(&prop),
        WidthBalance::WidestFirst
    );

    let shares = variable("CTL_CORE_COLUMN_SHARES", "1, 3");
    assert_eq!(open.column_shares_with(|_| None), Vec::<NonZeroU16>::new());
    assert_eq!(open.column_shares_with(&shares), vec![one, three]);
    assert_eq!(
        open.column_shares(&STATIC_SHARES)
            .column_shares_with(&shares),
        vec![two, one]
    );
    assert_eq!(
        open.column_shares_envs(&[]).column_shares_with(&shares),
        Vec::<NonZeroU16>::new()
    );

    let cap = variable("CTL_CORE_MAX_CELL_LINES", "2");
    let zero = variable("CTL_CORE_MAX_CELL_LINES", "0");
    assert_eq!(open.max_cell_lines_with(|_| None), None);
    assert_eq!(open.max_cell_lines_with(&cap), Some(two));
    assert_eq!(open.max_cell_lines_with(&zero), None);
    assert_eq!(open.max_cell_lines(None).max_cell_lines_with(&cap), None);
    assert_eq!(
        open.max_cell_lines(Some(three)).max_cell_lines_with(&cap),
        Some(three)
    );
    assert_eq!(
        open.max_cell_lines_envs(&[]).max_cell_lines_with(&cap),
        None
    );
}

#[cfg(feature = "app")]
#[test]
fn unaccepted_table_layout_variables_warn_and_are_ignored() {
    static SHARES: [NonZeroU16; 1] = [NonZeroU16::MIN];
    let bad = |name: &str| match name {
        "CTL_CORE_TABLE_BALANCE" => Some("equal".to_owned()),
        "CTL_CORE_COLUMN_SHARES" => Some("1,0".to_owned()),
        "CTL_CORE_MAX_CELL_LINES" => Some("-2".to_owned()),
        _ => None,
    };
    let options = RenderOptions::new(ColorMode::Never);
    assert_eq!(options.table_balance_with(bad), WidthBalance::WidestFirst);
    assert_eq!(options.column_shares_with(bad), Vec::<NonZeroU16>::new());
    assert_eq!(options.max_cell_lines_with(bad), None);
    assert_eq!(
        options.style_env_warnings(bad),
        [
            "CTL_CORE_TABLE_BALANCE=equal is ignored; use one of widest-first, proportional",
            "CTL_CORE_COLUMN_SHARES=1,0 is ignored; use comma-separated positive integers",
            "CTL_CORE_MAX_CELL_LINES=-2 is ignored; use a whole number of lines",
        ]
    );
    assert_eq!(
        options
            .table_balance(WidthBalance::Proportional)
            .column_shares(&SHARES)
            .max_cell_lines(None)
            .style_env_warnings(bad),
        Vec::<String>::new()
    );
}

#[test]
fn list_renders_hanging_indents_and_nested_blocks() {
    let doc = Document::new().list(
        List::bullets()
            .entry(Text::plain("Run ").code("pm verify").text(" first."))
            .entry(
                ListEntry::new("Prune unused trees:")
                    .code(CodeBlock::new(
                        "sh",
                        indoc! {"
                            pm store gc --dry-run
                            pm store gc
                        "},
                    ))
                    .bullets(["dry run first"]),
            ),
    );
    let rendered = doc.render(RenderOptions::new(ColorMode::Never).width(60));
    assert_eq!(
        rendered,
        indoc! {"
            · Run pm verify first.
            · Prune unused trees:

              pm store gc --dry-run
              pm store gc

              · dry run first
        "}
    );

    #[cfg(feature = "view")]
    assert_eq!(
        doc.to_markdown(),
        indoc! {"
            - Run `pm verify` first.
            - Prune unused trees:

              ```sh
              pm store gc --dry-run
              pm store gc
              ```

              - dry run first
        "}
    );
}

#[test]
fn numbered_list_aligns_multi_item_markers() {
    let doc = Document::new().numbered(["first item", "second item"]);
    let rendered = doc.render(RenderOptions::new(ColorMode::Never).width(40));
    assert_eq!(
        rendered,
        indoc! {"
            1. first item
            2. second item
        "}
    );
}

#[cfg(feature = "highlight")]
#[test]
fn code_block_highlights_known_languages_with_nishiki_only_when_coloured() {
    let doc = Document::new().code_block("rust", "let value = 42;");
    let coloured = doc.render(RenderOptions::new(ColorMode::Always).width(60));
    let plain = doc.render(RenderOptions::new(ColorMode::Never).width(60));
    let expected_plain = indoc! {"
        let value = 42;
    "};
    assert_eq!(plain, expected_plain);
    assert_ne!(coloured, plain);
    assert!(
        coloured.as_bytes().contains(&0x1b),
        "expected ANSI escapes: {coloured:?}"
    );

    let disabled = doc.render(
        RenderOptions::new(ColorMode::Always)
            .syntax_theme(None)
            .width(60),
    );
    assert_eq!(disabled, expected_plain);

    let multiline = Document::new().code_block(
        "sh",
        indoc! {r"
            toy status --json \
              | jq '.ok'
        "},
    );
    let highlighted_auto = multiline.render(RenderOptions::new(ColorMode::Auto).width(60));
    assert_eq!(
        highlighted_auto,
        indoc! {r"
            toy status --json \
              | jq '.ok'
        "},
        "multi-line highlight clears per-line token buffer without duplicating shorter lines"
    );
}

#[test]
fn unbounded_rule_inside_list_entry_keeps_natural_width() {
    let doc = Document::new()
        .list(List::bullets().entry(ListEntry::new("lead").nested(Document::new().rule(None))));
    let rendered = doc.render(RenderOptions::new(ColorMode::Never).fallback_width(None));
    let max_len = rendered
        .lines()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    assert_eq!(
        max_len, 42,
        "unbounded indented rule stays at indent + NATURAL_RULE_WIDTH: {rendered:?}"
    );
}
