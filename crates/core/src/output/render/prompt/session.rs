//! Interactive prompt session managing rail banners, embedded documents, live
//! redraws, and raw keyboard input.

use std::io::{self, Read, Stderr, Write};

use ctl_layout::{NoteBox, NoteFooter, NotePadding};
use ctl_term::{
    DEFAULT_ESCAPE_TIMEOUT, DetectOptions, EscapeProbe, KeyReader, LiveRegion, Probe, RawGuard,
    RawStdin, Stream, Terminal,
};
use ctl_text::{Context, Line, Renderable, Span, Style, Text as StyledText};

use super::error::PromptError;
use super::glyphs::PromptGlyphs;
use super::options::PromptOptions;
use super::theme::PromptTheme;
use super::widget::{FrameContext, NavigationMode, StepOutcome, Widget, WidgetStep};
use crate::document::Document;
use crate::render::DEFAULT_FALLBACK_WIDTH;

/// Runs a sequence of interactive prompts and embedded [`Document`] cards on a
/// vertical rail.
///
/// Use [`PromptSession::stderr`] for real terminal runs (stdout stays free for
/// machine-readable reports) and [`PromptSession::with_io`] for deterministic
/// tests over scripted streams.
#[derive(Debug)]
pub struct PromptSession<R, W> {
    reader: KeyReader<R>,
    writer: W,
    region: LiveRegion,
    terminal: Terminal,
    options: PromptOptions,
    theme: PromptTheme,
    glyphs: PromptGlyphs,
    use_raw_guard: bool,
}

impl PromptSession<RawStdin, Stderr> {
    /// Start an interactive prompt session reading from raw standard input and
    /// rendering to standard error.
    ///
    /// # Errors
    ///
    /// Returns [`PromptError::NotInteractive`] when either standard input or
    /// standard error is not attached to a terminal.
    pub fn stderr(options: PromptOptions) -> Result<Self, PromptError> {
        if !RawGuard::is_stdin_terminal() || !Probe::of(Stream::Stderr).is_terminal() {
            return Err(PromptError::NotInteractive);
        }
        let terminal = Terminal::from_process(
            Stream::Stderr,
            options.color_mode().into(),
            DetectOptions::new(),
        );
        let theme = options.resolved_prompt_theme();
        let glyphs = options.resolved_glyphs();
        let region = LiveRegion::for_terminal(terminal);
        Ok(Self {
            reader: KeyReader::new(
                RawStdin::new(),
                EscapeProbe::StdinTimeout(DEFAULT_ESCAPE_TIMEOUT),
            ),
            writer: io::stderr(),
            region,
            terminal,
            options,
            theme,
            glyphs,
            use_raw_guard: true,
        })
    }
}

impl<R: Read, W: Write> PromptSession<R, W> {
    /// Start a prompt session over explicit `reader`, `writer`, and `terminal`
    /// facts without querying or mutating OS terminal state.
    #[must_use]
    pub fn with_io(reader: R, writer: W, terminal: Terminal, options: PromptOptions) -> Self {
        let theme = options.resolved_prompt_theme();
        let glyphs = options.resolved_glyphs();
        let region = LiveRegion::for_terminal(terminal);
        Self {
            reader: KeyReader::new(reader, EscapeProbe::Direct),
            writer,
            region,
            terminal,
            options,
            theme,
            glyphs,
            use_raw_guard: false,
        }
    }

    /// Consume the session and return its underlying writer.
    #[must_use]
    pub fn into_writer(self) -> W {
        self.writer
    }

    /// The resolved layout width in terminal cells.
    #[must_use]
    pub fn width(&self) -> u16 {
        self.options
            .explicit_width()
            .or_else(|| self.terminal.width())
            .unwrap_or(DEFAULT_FALLBACK_WIDTH)
    }

    /// Draw the opening rail badge and optional muted subtitle:
    /// `┌  [ badge ]  subtitle`.
    ///
    /// # Errors
    ///
    /// Returns [`PromptError::Io`] if writing to the output stream fails.
    pub fn intro(&mut self, badge: &str, subtitle: Option<&str>) -> Result<(), PromptError> {
        let mut top = Line::new();
        top.push(Span::new(
            self.glyphs.intro_glyph(),
            self.theme.rail_style(),
        ));
        top.push(Span::new("  ", Style::new()));
        top.push(Span::new(format!(" {badge} "), self.theme.pill_style()));
        if let Some(sub) = subtitle {
            top.push(Span::new("  ", Style::new()));
            top.push(Span::new(sub, self.theme.muted_style()));
        }
        let spacer = Line::from(Span::new(self.glyphs.rail_glyph(), self.theme.rail_style()));
        self.region.write_static(&mut self.writer, &[top, spacer])?;
        Ok(())
    }

    /// Draw a titled rail note card wrapping plain text.
    ///
    /// # Errors
    ///
    /// Returns [`PromptError::Io`] if writing to the output stream fails.
    pub fn note(&mut self, title: &str, body: &str) -> Result<(), PromptError> {
        self.render_card(title, &StyledText::plain(body))
    }

    /// Draw a titled rail note card embedding any semantic [`Document`]
    /// (`Fields`, `Table`, `Notice`, `Section`, `Paragraph`) rendered through
    /// `ctl-core`'s active [`Theme`](crate::Theme).
    ///
    /// # Errors
    ///
    /// Returns [`PromptError::Io`] if writing to the output stream fails.
    pub fn document(&mut self, title: &str, document: &Document) -> Result<(), PromptError> {
        let widget = self
            .options
            .resolved_render_options()
            .document_widget(document);
        self.render_card(title, &widget)
    }

    /// Draw the closing completion banner: `└  ✔  {message}`.
    ///
    /// # Errors
    ///
    /// Returns [`PromptError::Io`] if writing to the output stream fails.
    pub fn outro(&mut self, message: &str) -> Result<(), PromptError> {
        let mut line = Line::new();
        line.push(Span::new(
            self.glyphs.rail_end_glyph(),
            self.theme.rail_style(),
        ));
        line.push(Span::new("  ", Style::new()));
        line.push(Span::new(self.glyphs.done_glyph(), self.theme.done_style()));
        line.push(Span::new("  ", Style::new()));
        line.push(Span::new(message, self.theme.title_style()));
        self.region.write_static(&mut self.writer, &[line])?;
        Ok(())
    }

    /// Draw the closing cancellation banner: `└  ✘  {message}`.
    ///
    /// # Errors
    ///
    /// Returns [`PromptError::Io`] if writing to the output stream fails.
    pub fn outro_cancel(&mut self, message: &str) -> Result<(), PromptError> {
        let mut line = Line::new();
        line.push(Span::new(
            self.glyphs.rail_end_glyph(),
            self.theme.rail_style(),
        ));
        line.push(Span::new("  ", Style::new()));
        line.push(Span::new(
            self.glyphs.error_glyph(),
            self.theme.error_style(),
        ));
        line.push(Span::new("  ", Style::new()));
        line.push(Span::new(message, self.theme.error_style()));
        self.region.write_static(&mut self.writer, &[line])?;
        Ok(())
    }

    /// Run a standalone interactive [`Widget`] to completion.
    ///
    /// # Errors
    ///
    /// Returns [`PromptError::Cancelled`] on cancellation,
    /// [`PromptError::EmptyChoices`] when a selection widget has no choices, or
    /// [`PromptError::Io`] on stream I/O failure.
    pub fn ask<Wdg: Widget>(&mut self, mut widget: Wdg) -> Result<Wdg::Output, PromptError> {
        match self.ask_step(&mut widget, NavigationMode::ForwardOnly, None)? {
            StepOutcome::Submitted(value) => Ok(value),
            StepOutcome::Back | StepOutcome::Cancelled => Err(PromptError::Cancelled),
        }
    }

    /// Run a [`Widget`] as one step with optional `Shift+Tab` back navigation
    /// and `(current, total)` progress display.
    ///
    /// # Errors
    ///
    /// Returns [`PromptError::EmptyChoices`] on empty selection widgets or
    /// [`PromptError::Io`] on stream or raw-mode I/O failure.
    pub fn ask_step<Wdg: Widget>(
        &mut self,
        widget: &mut Wdg,
        navigation: NavigationMode,
        progress: Option<(usize, usize)>,
    ) -> Result<StepOutcome<Wdg::Output>, PromptError> {
        widget.check_ready()?;

        let _raw_guard = self.use_raw_guard.then(RawGuard::enter).transpose()?;

        let width = self.width();
        let ctx = FrameContext::new(
            &self.theme,
            &self.glyphs,
            width,
            self.options.box_chars_mode(),
            self.options.max_visible_rows(),
            self.options.hint_visibility(),
            navigation,
            progress,
        );

        let result = loop {
            let active = widget.render_active(&ctx);
            let cursor = widget.cursor_position(&ctx);
            if let Err(err) = self
                .region
                .redraw_with_cursor(&mut self.writer, &active, cursor)
            {
                let _ = self.region.finish(&mut self.writer);
                return Err(PromptError::from(err));
            }
            let key = match self.reader.read_key() {
                Ok(key) => key,
                Err(err) => {
                    let _ = self.region.finish(&mut self.writer);
                    return Err(PromptError::from(err));
                }
            };
            match widget.handle_key(key, navigation) {
                WidgetStep::Continue => {}
                WidgetStep::Submit(value) => {
                    let committed = widget.render_submitted(&ctx, &value);
                    if let Err(err) = self.region.commit(&mut self.writer, &committed) {
                        let _ = self.region.finish(&mut self.writer);
                        return Err(PromptError::from(err));
                    }
                    break StepOutcome::Submitted(value);
                }
                WidgetStep::Back => {
                    if let Err(err) = self.region.clear(&mut self.writer) {
                        let _ = self.region.finish(&mut self.writer);
                        return Err(PromptError::from(err));
                    }
                    self.region.finish(&mut self.writer)?;
                    break StepOutcome::Back;
                }
                WidgetStep::Cancel => {
                    let cancelled = widget.render_cancelled(&ctx);
                    if let Err(err) = self.region.commit(&mut self.writer, &cancelled) {
                        let _ = self.region.finish(&mut self.writer);
                        return Err(PromptError::from(err));
                    }
                    break StepOutcome::Cancelled;
                }
            }
        };

        Ok(result)
    }

    fn render_card(&mut self, title: &str, child: &dyn Renderable) -> Result<(), PromptError> {
        let context = Context::new(self.width()).using_box_chars(self.options.box_chars_mode());
        let styled_title = StyledText::styled(title, self.theme.title_style());
        let card = NoteBox::new(styled_title, child)
            .marker(self.glyphs.note_glyph())
            .marker_style(self.theme.accent_style())
            .border_style(self.theme.rail_style())
            .footer(NoteFooter::Rail)
            .padding(NotePadding::Blank);
        let mut lines = card.render(&context);
        lines.push(Line::from(Span::new(
            self.glyphs.rail_glyph(),
            self.theme.rail_style(),
        )));
        self.region.write_static(&mut self.writer, &lines)?;
        Ok(())
    }
}
