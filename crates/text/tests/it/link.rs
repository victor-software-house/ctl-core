//! Link validation and `file://` links.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

use ctl_text::anstyle::AnsiColor;
use ctl_text::{
    Context, Line, Link, LinkError, MAX_LINK_LEN, Overflow, Renderable, Span, Style, TAB_WIDTH,
    Text,
};
use indoc::indoc;
use rstest::rstest;

#[rstest]
#[case::http("http://example.test")]
#[case::https_query_fragment("https://example.test/a?b=c;d#e")]
#[case::file_uppercase("FILE:///tmp/a")]
#[case::https_mixed_case("HtTpS://example.test")]
fn accepts_the_three_schemes(#[case] url: &str) {
    assert_eq!(
        Link::new(url).map(|link| link.to_string()),
        Ok(url.to_owned())
    );
}

#[rstest]
#[case::empty("")]
#[case::bare_host("example.test")]
#[case::ftp("ftp://example.test")]
#[case::javascript("javascript:alert(1)")]
#[case::mailto("mailto:a@example.test")]
#[case::missing_slashes("https:example.test")]
#[case::empty_https("https://")]
#[case::empty_file("file://")]
#[case::unknown_prefix("xhttps://example.test")]
fn refuses_every_other_scheme_and_an_empty_rest(#[case] url: &str) {
    assert_eq!(Link::new(url), Err(LinkError::Scheme), "{url:?}");
}

#[rstest]
#[case::esc_st("https://example.test/\u{1b}\\", '\u{1b}')]
#[case::bel("https://example.test/\u{7}", '\u{7}')]
#[case::c1_st("https://example.test/\u{9c}", '\u{9c}')]
#[case::newline("https://example.test/\n", '\n')]
#[case::rlo("https://example.test/\u{202e}", '\u{202e}')]
#[case::line_sep("https://example.test/\u{2028}", '\u{2028}')]
fn refuses_a_character_that_could_end_the_sequence(#[case] url: &str, #[case] character: char) {
    assert_eq!(Link::new(url), Err(LinkError::Unsafe(character)), "{url:?}");
}

#[test]
fn refuses_a_space_and_non_ascii_text() {
    assert_eq!(
        Link::new("https://example.test/a b"),
        Err(LinkError::Unencoded(' '))
    );
    assert_eq!(
        Link::new("https://example.test/caf\u{e9}"),
        Err(LinkError::Unencoded('\u{e9}'))
    );
}

#[test]
fn the_length_cap_is_inclusive() {
    let prefix = "https://example.test/";
    let at_cap = format!("{prefix}{}", "a".repeat(MAX_LINK_LEN - prefix.len()));
    Link::new(&at_cap).unwrap();
    let over = format!("{at_cap}a");
    assert_eq!(
        Link::new(over),
        Err(LinkError::TooLong {
            length: MAX_LINK_LEN + 1
        })
    );
}

#[test]
fn a_file_link_encodes_spaces_and_non_ascii_names() {
    assert_eq!(
        Link::file("/Users/ana/My Docs/caf\u{e9} \u{65e5}\u{672c}.txt").map(|l| l.to_string()),
        Ok("file:///Users/ana/My%20Docs/caf%C3%A9%20%E6%97%A5%E6%9C%AC.txt".to_owned())
    );
}

#[test]
fn a_file_link_encodes_reserved_characters_and_keeps_unreserved_ones() {
    assert_eq!(
        Link::file("/a/b-c_d.e~f/#?%&;:@").map(|l| l.to_string()),
        Ok("file:///a/b-c_d.e~f/%23%3F%25%26%3B%3A%40".to_owned())
    );
}

#[test]
fn a_file_link_encodes_bytes_that_are_not_utf8_and_controls() {
    let path = OsStr::from_bytes(b"/tmp/\xff\x1b\n");
    assert_eq!(
        Link::file(path).map(|l| l.to_string()),
        Ok("file:///tmp/%FF%1B%0A".to_owned())
    );
}

#[test]
fn a_file_link_needs_an_absolute_path() {
    assert_eq!(Link::file("notes.txt"), Err(LinkError::RelativePath));
    assert_eq!(Link::file(""), Err(LinkError::RelativePath));
}

#[test]
fn a_file_link_over_the_cap_is_refused() {
    let path = format!("/{}", "\u{e9}".repeat(MAX_LINK_LEN));
    assert!(matches!(
        Link::file(path),
        Err(LinkError::TooLong { length: _ })
    ));
}

#[test]
fn the_root_is_a_file_link() {
    assert_eq!(
        Link::file("/").map(|l| l.to_string()),
        Ok("file:///".to_owned())
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "test fixture helper uses a valid static URL"
)]
fn release() -> Link {
    Link::new("https://example.test/releases/tag/pkg@1.2.3").unwrap()
}

fn blue() -> Style {
    Style::new().fg_color(Some(AnsiColor::Blue.into()))
}

fn rendered(text: &Text, width: u16) -> Vec<Line> {
    text.render(&Context::new(width))
}

#[test]
fn a_span_keeps_its_link_and_prints_only_its_text() {
    let span = Span::linked("see \u{1b}[2Jnotes", blue(), release());
    assert_eq!(span.link(), Some(&release()));
    assert_eq!(span.text(), "see [2Jnotes");
    assert_eq!(span.to_string(), "see [2Jnotes");
    assert_eq!(Span::new("see notes", blue()).link(), None);
    assert_eq!(Span::from("see notes").link(), None);
}

#[rstest]
fn a_linked_span_wrapped_across_lines_carries_the_link_on_each_line(
    #[values(Overflow::KeepWords, Overflow::Fold)] overflow: Overflow,
) {
    let anchor = release();
    let linked = Text::linked("alpha beta gamma delta epsilon", blue(), anchor.clone());
    let plain = Text::styled("alpha beta gamma delta epsilon", blue());
    let lines = rendered(&linked.overflow(overflow), 11);
    assert_eq!(lines.len(), 3, "{lines:?}");
    for line in &lines {
        assert_ne!(line.spans().len(), 0);
        assert!(
            line.spans().iter().all(|span| span.link() == Some(&anchor)),
            "{line:?}"
        );
    }
    let widths = |lines: &[Line]| lines.iter().map(Line::width).collect::<Vec<_>>();
    let unlinked = rendered(&plain.overflow(overflow), 11);
    assert_eq!(widths(&lines), widths(&unlinked));
    assert_eq!(
        lines.iter().map(ToString::to_string).collect::<Vec<_>>(),
        unlinked.iter().map(ToString::to_string).collect::<Vec<_>>()
    );
}

#[test]
fn a_word_folded_inside_a_linked_span_keeps_the_link_on_each_piece() {
    let anchor = release();
    let text = Text::linked("abcdefghijklmnopqrstuvwxyz", Style::new(), anchor.clone())
        .overflow(Overflow::Fold);
    let lines = rendered(&text, 10);
    assert_eq!(lines.len(), 3);
    assert!(lines.iter().all(|line| line.spans().len() == 1));
    assert!(
        lines
            .iter()
            .all(|line| line.spans()[0].link() == Some(&anchor))
    );
}

#[test]
fn every_line_of_a_linked_newline_keeps_the_link() {
    let anchor = release();
    let text = Text::linked(
        indoc! {"
            first
            second"},
        Style::new(),
        anchor.clone(),
    );
    let lines = rendered(&text, 80);
    assert_eq!(lines.len(), 2);
    assert!(
        lines
            .iter()
            .all(|line| line.spans()[0].link() == Some(&anchor))
    );
}

#[test]
fn a_linked_tab_keeps_the_link_over_the_padding() {
    let anchor = release();
    let text = Text::linked("a\tb", Style::new(), anchor.clone());
    let lines = rendered(&text, 80);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].spans().len(), 1);
    assert_eq!(lines[0].spans()[0].link(), Some(&anchor));
    assert_eq!(lines[0].to_string(), "a       b");
}

#[test]
fn a_truncated_line_keeps_the_link_on_the_cut_text_and_the_ellipsis() {
    let anchor = release();
    let line = Line::from(Span::linked(
        "a long title that is cut",
        blue(),
        anchor.clone(),
    ));
    let cut = line.truncate(10);
    assert_eq!(cut.to_string(), "a long ti…");
    assert_eq!(cut.width(), 10);
    assert_eq!(cut.spans().len(), 1);
    assert_eq!(cut.spans()[0].link(), Some(&anchor));
}

#[test]
fn a_cut_inside_a_span_after_a_plain_span_links_only_the_linked_part() {
    let anchor = release();
    let mut line = Line::from(Span::new("id ", Style::new()));
    line.push(Span::linked("a long title", Style::new(), anchor.clone()));
    let cut = line.truncate(9);
    assert_eq!(cut.to_string(), "id a lon…");
    let links: Vec<_> = cut.spans().iter().map(Span::link).collect();
    assert_eq!(links, [None, Some(&anchor)]);
}

#[test]
fn an_ellipsis_cut_keeps_the_link() {
    let anchor = release();
    let text = Text::linked("a long title that is cut", Style::new(), anchor.clone())
        .overflow(Overflow::Ellipsis);
    let lines = rendered(&text, 8);
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0]
            .spans()
            .iter()
            .all(|span| span.link() == Some(&anchor))
    );
}

#[test]
fn spans_of_one_style_join_only_when_their_links_are_equal() {
    let anchor = release();
    let other = Link::new("https://example.test/other").unwrap();
    let mut line = Line::new();
    line.push(Span::linked("a", Style::new(), anchor.clone()));
    line.push(Span::linked("b", Style::new(), anchor));
    assert_eq!(line.spans().len(), 1);
    line.push(Span::linked("c", Style::new(), other));
    line.push(Span::new("d", Style::new()));
    line.push(Span::new("e", Style::new()));
    let pieces: Vec<_> = line.spans().iter().map(Span::text).collect();
    assert_eq!(pieces, ["ab", "c", "de"]);
}

#[test]
fn texts_of_one_style_join_only_when_their_links_are_equal() {
    let anchor = release();
    let mut linked = Text::linked("a", Style::new(), anchor.clone());
    linked.push("b", Style::new());
    linked.push_linked("c", Style::new(), anchor);
    let lines = linked.lines(TAB_WIDTH);
    assert_eq!(lines.len(), 1);
    let pieces: Vec<_> = lines[0].spans().iter().map(Span::text).collect();
    assert_eq!(pieces, ["a", "b", "c"]);
}

#[test]
fn a_text_made_from_a_linked_span_keeps_the_link() {
    let anchor = release();
    let text = Text::from(Span::linked("see notes", Style::new(), anchor.clone()));
    assert_eq!(text, Text::linked("see notes", Style::new(), anchor));
    assert_ne!(text, Text::plain("see notes"));
}

#[test]
fn a_combining_mark_after_a_linked_span_joins_it_and_its_link() {
    let anchor = release();
    let mut line = Line::from(Span::linked("e", Style::new(), anchor.clone()));
    line.push(Span::new("\u{301}", blue()));
    assert_eq!(line.spans().len(), 1);
    assert_eq!(line.spans()[0].link(), Some(&anchor));
    assert_eq!(line.width(), 1);
}
