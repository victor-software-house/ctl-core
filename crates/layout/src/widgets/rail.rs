//! A titled rail card framing any [`Renderable`] child.

use std::{fmt, iter};

use ctl_text::{BoxChars, Context, Line, Measurement, Overflow, Renderable, Span, Style, Text};

use crate::table::lines::spaces;

/// Horizontal border chrome when a card uses two-cell side padding: left rail,
/// two inner left spaces, two inner right spaces, and right rail.
const WIDE_CHROME: u16 = 6;

/// Horizontal border chrome on narrow widths: left rail, one inner space on
/// each side, and right rail.
const NARROW_CHROME: u16 = 4;

/// Minimum card width at which two-cell inner side padding fits comfortably.
const WIDE_THRESHOLD: u16 = 10;

/// Minimum card width that still draws both side borders and at least one cell
/// of body content.
const MIN_BOX_WIDTH: u16 = 5;

/// How the bottom-left corner of a [`NoteBox`] connects to surrounding rail
/// lines.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum NoteFooter {
    /// Continue a vertical rail below the card (`├` in Unicode, `+` in ASCII).
    #[default]
    Rail,
    /// Close the card without continuing a vertical rail (`╰` in Unicode, `+`
    /// in ASCII).
    Closed,
}

/// Vertical interior padding inside a [`NoteBox`].
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum NotePadding {
    /// Leave one blank interior row above and below the body.
    #[default]
    Blank,
    /// Draw the body directly between the top and bottom borders.
    Tight,
}

/// Border characters for one [`NoteBox`] render.
#[derive(Clone, Copy, Debug)]
struct RailChars {
    default_marker: &'static str,
    rail: char,
    fill: char,
    top_right: char,
    bottom_left: char,
    bottom_right: char,
}

impl RailChars {
    fn for_context(box_chars: BoxChars, footer: NoteFooter) -> Self {
        if box_chars == BoxChars::Ascii {
            Self {
                default_marker: "+",
                rail: '|',
                fill: '-',
                top_right: '+',
                bottom_left: '+',
                bottom_right: '+',
            }
        } else {
            let bottom_left = match footer {
                NoteFooter::Rail => '├',
                NoteFooter::Closed => '╰',
            };
            Self {
                default_marker: "◇",
                rail: '│',
                fill: '─',
                top_right: '╮',
                bottom_left,
                bottom_right: '╯',
            }
        }
    }
}

/// A titled card framed on a vertical rail around any [`Renderable`] child.
///
/// The card emits plain lines of styled spans with no escape sequences. Under
/// [`BoxChars::Unicode`] it draws rounded right corners (`╮` and `╯`), a
/// header marker (`◇` by default), and a left rail (`│`) ending in `├`
/// ([`NoteFooter::Rail`]) or `╰` ([`NoteFooter::Closed`]). Under
/// [`BoxChars::Ascii`] it uses `+`, `-`, and `|`.
///
/// ```
/// use ctl_layout::{Context, NoteBox, Record, Renderable};
///
/// let card = NoteBox::new("Detected", Record::new().row("repo", "org/app"));
/// let lines: Vec<String> = card
///     .render(&Context::new(28))
///     .iter()
///     .map(ToString::to_string)
///     .collect();
/// assert_eq!(
///     lines,
///     [
///         "◇  Detected ───────────────╮",
///         "│                          │",
///         "│  repo  org/app           │",
///         "│                          │",
///         "├──────────────────────────╯",
///     ]
/// );
/// ```
pub struct NoteBox<'a> {
    title: Text,
    child: Box<dyn Renderable + 'a>,
    marker: Option<String>,
    marker_style: Style,
    border_style: Style,
    footer: NoteFooter,
    padding: NotePadding,
}

impl<'a> NoteBox<'a> {
    /// Wrap `child` in a rail card titled `title`.
    #[must_use]
    pub fn new(title: impl Into<Text>, child: impl Renderable + 'a) -> Self {
        Self {
            title: title.into(),
            child: Box::new(child),
            marker: None,
            marker_style: Style::new(),
            border_style: Style::new(),
            footer: NoteFooter::default(),
            padding: NotePadding::default(),
        }
    }

    /// Replace the default top-left marker (`◇` in Unicode, `+` in ASCII).
    #[must_use]
    pub fn marker(mut self, marker: impl Into<String>) -> Self {
        self.marker = Some(marker.into());
        self
    }

    /// Set the style applied to the top-left header marker.
    #[must_use]
    pub const fn marker_style(mut self, style: Style) -> Self {
        self.marker_style = style;
        self
    }

    /// Set the style applied to the rail and box borders.
    #[must_use]
    pub const fn border_style(mut self, style: Style) -> Self {
        self.border_style = style;
        self
    }

    /// Set how the bottom-left corner connects to a rail below.
    #[must_use]
    pub const fn footer(mut self, footer: NoteFooter) -> Self {
        self.footer = footer;
        self
    }

    /// Set vertical interior padding around the body.
    #[must_use]
    pub const fn padding(mut self, padding: NotePadding) -> Self {
        self.padding = padding;
        self
    }

    fn side_padding(box_width: u16) -> u16 {
        if box_width >= WIDE_THRESHOLD { 2 } else { 1 }
    }

    fn inner_width(box_width: u16) -> u16 {
        let side = Self::side_padding(box_width);
        let chrome = side.saturating_mul(2).saturating_add(2);
        box_width.saturating_sub(chrome).max(1)
    }

    fn active_marker(&self, chars: RailChars) -> Span {
        let text = self.marker.as_deref().unwrap_or(chars.default_marker);
        Span::new(text, self.marker_style)
    }

    fn resolved_width(&self, context: &Context, chars: RailChars) -> u16 {
        if !context.is_unbounded() {
            return context.width().max(MIN_BOX_WIDTH);
        }
        let child_max = self.child.measure(context).maximum();
        let marker_width = self.active_marker(chars).width();
        let title_max = self.title.measure_as(context, Overflow::Ellipsis).maximum();
        let header_natural = if title_max == 0 {
            marker_width.saturating_add(3)
        } else {
            marker_width.saturating_add(title_max).saturating_add(5)
        };
        child_max
            .saturating_add(WIDE_CHROME)
            .max(header_natural)
            .max(MIN_BOX_WIDTH)
    }

    fn render_top(&self, context: &Context, chars: RailChars, box_width: u16) -> Line {
        let marker = self.active_marker(chars);
        let marker_width = marker.width();
        let mut line = Line::new();
        line.push(marker);

        let title_room = box_width.saturating_sub(marker_width.saturating_add(5));
        let rendered_title = if title_room == 0 {
            None
        } else {
            self.title
                .render_as(&context.at_width(title_room), Overflow::Ellipsis)
                .into_iter()
                .find(|entry| !entry.is_empty())
        };

        let fill = rendered_title.map_or_else(
            || box_width.saturating_sub(marker_width.saturating_add(2)),
            |title_line| {
                line.push(spaces(2));
                line.extend(title_line.spans().iter().cloned());
                let used = marker_width
                    .saturating_add(2)
                    .saturating_add(title_line.width());
                box_width.saturating_sub(used.saturating_add(2))
            },
        );
        let mut tail = String::with_capacity(usize::from(fill) + 2);
        tail.push(' ');
        tail.extend(iter::repeat_n(chars.fill, usize::from(fill)));
        tail.push(chars.top_right);
        line.push(Span::new(tail, self.border_style));
        line
    }

    fn render_blank(&self, chars: RailChars, box_width: u16) -> Line {
        let mut line = Line::new();
        let rail = chars.rail.to_string();
        line.push(Span::new(&rail, self.border_style));
        line.push(spaces(box_width.saturating_sub(2)));
        line.push(Span::new(rail, self.border_style));
        line
    }

    fn render_body_line(&self, chars: RailChars, side: u16, inner_width: u16, body: &Line) -> Line {
        let mut line = Line::new();
        let rail = chars.rail.to_string();
        line.push(Span::new(&rail, self.border_style));
        line.push(spaces(side));
        line.extend(body.spans().iter().cloned());
        let trailing = inner_width
            .saturating_sub(body.width())
            .saturating_add(side);
        line.push(spaces(trailing));
        line.push(Span::new(rail, self.border_style));
        line
    }

    fn render_bottom(&self, chars: RailChars, box_width: u16) -> Line {
        let fill = box_width.saturating_sub(2);
        let mut text = String::with_capacity(usize::from(fill) + 2);
        text.push(chars.bottom_left);
        text.extend(iter::repeat_n(chars.fill, usize::from(fill)));
        text.push(chars.bottom_right);
        Line::from(Span::new(text, self.border_style))
    }
}

impl fmt::Debug for NoteBox<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NoteBox")
            .field("title", &self.title)
            .field("marker", &self.marker)
            .field("footer", &self.footer)
            .field("padding", &self.padding)
            .finish_non_exhaustive()
    }
}

impl Renderable for NoteBox<'_> {
    fn measure(&self, context: &Context) -> Measurement {
        let child_context = context.at_width(Self::inner_width(context.width().max(MIN_BOX_WIDTH)));
        let measured = self.child.measure(&child_context);
        let title_measured = self.title.measure_as(context, Overflow::Ellipsis);
        let min_width = measured
            .minimum()
            .saturating_add(NARROW_CHROME)
            .max(MIN_BOX_WIDTH);
        let max_width = measured
            .maximum()
            .saturating_add(WIDE_CHROME)
            .max(title_measured.maximum().saturating_add(WIDE_CHROME))
            .max(min_width);
        Measurement::new(min_width, max_width)
    }

    fn render(&self, context: &Context) -> Vec<Line> {
        let chars = RailChars::for_context(context.box_chars(), self.footer);
        let box_width = self.resolved_width(context, chars);
        let side = Self::side_padding(box_width);
        let inner_width = Self::inner_width(box_width);
        let child_lines = self.child.render(&context.at_width(inner_width));

        let mut out = Vec::with_capacity(child_lines.len().saturating_add(4));
        out.push(self.render_top(context, chars, box_width));
        if self.padding == NotePadding::Blank {
            out.push(self.render_blank(chars, box_width));
        }
        for body in &child_lines {
            out.push(self.render_body_line(chars, side, inner_width, body));
        }
        if self.padding == NotePadding::Blank {
            out.push(self.render_blank(chars, box_width));
        }
        out.push(self.render_bottom(chars, box_width));
        out
    }
}
