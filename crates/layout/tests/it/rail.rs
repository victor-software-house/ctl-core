//! Layout tests for [`NoteBox`] rail cards across Unicode, ASCII, narrow,
//! unbounded, and custom footer/padding settings.

use ctl_layout::{NoteBox, NoteFooter, NotePadding, Record, RecordStyle};
use ctl_text::anstyle::AnsiColor;
use ctl_text::{BoxChars, Context, Renderable, Style, Text};

fn render_plain(widget: &dyn Renderable, context: &Context) -> Vec<String> {
    widget
        .render(context)
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn unicode_rail_card_frames_record_with_exact_width() {
    let card = NoteBox::new(
        "Detected repository",
        Record::new()
            .style(RecordStyle::KeysLeft)
            .row("repo", "org/verctl")
            .row("branch", "main"),
    );
    let rendered = render_plain(&card, &Context::new(40));
    assert_eq!(
        rendered,
        [
            "◇  Detected repository ────────────────╮",
            "│                                      │",
            "│  repo    org/verctl                  │",
            "│  branch  main                        │",
            "│                                      │",
            "├──────────────────────────────────────╯",
        ]
    );
    for line in &rendered {
        assert!(!line.contains('\x1b'));
    }
}

#[test]
fn ascii_card_uses_plain_box_characters_and_closed_footer() {
    let card = NoteBox::new("Summary", Text::plain("all checks passed"))
        .footer(NoteFooter::Closed)
        .padding(NotePadding::Tight);
    let rendered = render_plain(&card, &Context::new(32).using_box_chars(BoxChars::Ascii));
    assert_eq!(
        rendered,
        [
            "+  Summary --------------------+",
            "|  all checks passed           |",
            "+------------------------------+",
        ]
    );
}

#[test]
fn unicode_closed_footer_uses_rounded_bottom_left() {
    let card = NoteBox::new("Done", Text::plain("ready"))
        .footer(NoteFooter::Closed)
        .padding(NotePadding::Tight);
    let rendered = render_plain(&card, &Context::new(20));
    assert_eq!(
        rendered,
        [
            "◇  Done ───────────╮",
            "│  ready           │",
            "╰──────────────────╯",
        ]
    );
}

#[test]
fn custom_marker_and_styles_attach_to_border_spans() {
    let cyan = Style::new().fg_color(Some(AnsiColor::Cyan.into()));
    let muted = Style::new().fg_color(Some(AnsiColor::BrightBlack.into()));
    let card = NoteBox::new("Info", Text::plain("ok"))
        .marker("◆")
        .marker_style(cyan)
        .border_style(muted)
        .padding(NotePadding::Tight);
    let lines = card.render(&Context::new(20));
    assert_eq!(lines[0].spans()[0].text(), "◆");
    assert_eq!(lines[0].spans()[0].style(), cyan);
    assert_eq!(lines[2].spans()[0].style(), muted);
}

#[test]
fn empty_title_and_unbounded_context_size_to_content() {
    let card = NoteBox::new("", Text::plain("short body")).padding(NotePadding::Tight);
    let measured = card.measure(&Context::unbounded());
    assert!(measured.maximum() >= 16);
    let rendered = render_plain(&card, &Context::unbounded());
    assert_eq!(
        rendered,
        ["◇ ─────────────╮", "│  short body  │", "├──────────────╯",]
    );
}

#[test]
fn narrow_width_truncates_title_without_overflowing() {
    let card =
        NoteBox::new("Very long repository heading", Text::plain("ok")).padding(NotePadding::Tight);
    let rendered = render_plain(&card, &Context::new(14));
    assert_eq!(rendered.len(), 3);
    assert_eq!(rendered[0].chars().count(), 14);
    assert_eq!(rendered[2].chars().count(), 14);
    assert!(rendered[0].contains('…'));
}
