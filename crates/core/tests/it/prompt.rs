//! Integration tests for `ctl_core::prompt`: widgets, rail rendering,
//! embedded documents, forms, presets, colour/plain parity, custom widgets,
//! and error handling.

use std::io::{self, Cursor, ErrorKind, Write};

use ctl_core::Theme;
use ctl_core::color::ColorMode;
use ctl_core::document::{Document, Fields, Notice, NoticeLevel, Table};
use ctl_core::prompt::{
    Choice, Confirm, Form, FrameContext, HintVisibility, Input, MultiSelect, NavigationMode,
    Password, PromptError, PromptGlyphs, PromptOptions, PromptSession, PromptTheme, RailTone,
    Select, StepMeta, StepNav, ValueTone, Widget, WidgetStep,
};
use ctl_core::render::RenderOptions;
use ctl_core::term::{ColorMode as TermColor, DetectOptions, Key, Probe, Terminal};
use ctl_core::text::anstyle::{AnsiColor, Style};
use ctl_core::text::{BoxChars, Line, Span};

fn test_terminal(mode: TermColor, width: u16) -> Terminal {
    let env = |_: &str| None;
    Terminal::from_probe(
        Probe::terminal(Some(width)),
        mode,
        DetectOptions::new().width(width),
        &env,
    )
}

fn pipe_terminal(mode: TermColor, width: u16) -> Terminal {
    let env = |_: &str| None;
    Terminal::from_probe(
        Probe::Redirected,
        mode,
        DetectOptions::new().width(width),
        &env,
    )
}

#[derive(Debug)]
struct FailingWriter(ErrorKind);

impl Write for FailingWriter {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(self.0, "broken writer"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::new(self.0, "broken flush"))
    }
}

#[test]
fn full_session_with_document_widgets_and_no_triangle_symbol() {
    // Sequence:
    // 1. Select: Down -> Enter (picks "yaml")
    // 2. MultiSelect (required, max 2): Enter (warning!), Space (item 0), Down,
    //    Space (item 1), Down, Space (item 2 -> 3 selected), Enter (max
    //    warning!), Space (deselect item 2 -> 2 selected), Enter (ok)
    // 3. Confirm (default yes): Left (No), y (Yes), Enter -> true
    // 4. Input (validated): Enter on empty (warning!), type "org/repo", Left,
    //    Left, Backspace, type "X", End, Enter -> "org/rXpo"
    // 5. Password (validated): Enter on empty (warning!), type "s3cr3t", Enter
    let mut keys = Vec::new();
    keys.extend_from_slice(b"\x1b[B\r");
    keys.extend_from_slice(b"\r \x1b[B \x1b[B \r \r");
    keys.extend_from_slice(b"\x1b[Dy\r");
    keys.extend_from_slice(b"\rorg/repo\x1b[D\x1b[D\x7fX\x1b[F\r");
    keys.extend_from_slice(b"\rs3cr3t\r");

    let terminal = test_terminal(TermColor::Always, 76);
    let options = PromptOptions::new().color(ColorMode::Always).width(76);
    let mut session = PromptSession::with_io(Cursor::new(keys), Vec::new(), terminal, options);

    session
        .intro("ver init", Some("v0.10.0"))
        .expect("intro writes");
    session
        .note("Tip", "Press Shift+Tab to step back")
        .expect("note writes");

    let doc = Document::new()
        .fields(
            Fields::new()
                .row("repo", "org/verctl")
                .row("branch", "main"),
        )
        .table(Table::new(["package", "version"]).row(["ver", "0.10.0"]))
        .notice(Notice::new(NoticeLevel::Success, "ready to configure"));
    session
        .document("Detected repository", &doc)
        .expect("document card writes");

    let format = session
        .ask(
            Select::new(
                "Config format",
                vec![
                    Choice::new("toml", "TOML").hint(".config/ver.toml"),
                    Choice::new("yaml", "YAML").hint(".config/ver.yaml"),
                ],
            )
            .initial(0),
        )
        .expect("select succeeds");
    assert_eq!(format, "yaml");

    let targets = session
        .ask(
            MultiSelect::new(
                "Release targets",
                vec![
                    Choice::new("linux-x64", "linux-x64").hint("glibc"),
                    Choice::new("macos-arm64", "macos-arm64").hint("apple silicon"),
                    Choice::new("linux-musl", "linux-musl").hint("static"),
                ],
            )
            .required()
            .max_selected(2),
        )
        .expect("multiselect succeeds");
    assert_eq!(targets, ["linux-x64", "macos-arm64"]);

    let confirm = session
        .ask(Confirm::new("Write changes?").default_yes())
        .expect("confirm succeeds");
    assert!(confirm);

    let repo = session
        .ask(
            Input::new("Repository slug")
                .placeholder("owner/repo")
                .validator(|text| {
                    if text.contains('/') { Ok(()) } else { Err("expected owner/repo".to_owned()) }
                }),
        )
        .expect("input succeeds");
    assert_eq!(repo, "org/rXpo");

    let token = session
        .ask(
            Password::new("Registry token")
                .placeholder("paste token")
                .validator(|secret| {
                    if secret.len() >= 4 { Ok(()) } else { Err("token too short".to_owned()) }
                }),
        )
        .expect("password succeeds");
    assert_eq!(token, "s3cr3t");

    session
        .outro("Configuration written")
        .expect("outro writes");

    let output = String::from_utf8(session.into_writer()).expect("valid utf-8");
    assert!(output.contains('\x1b'));
    assert!(output.contains(" ver init "));
    assert!(output.contains("Detected repository"));
    assert!(output.contains("org/verctl"));
    assert!(output.contains("select at least 1 item"));
    assert!(output.contains("select at most 2 items"));
    assert!(output.contains("expected owner/repo"));
    assert!(output.contains("token too short"));
    assert!(output.contains("(hidden)"));
    assert!(!output.contains("s3cr3t"));
    assert!(output.contains('✔'));
    assert!(output.contains('!'));
    assert!(!output.contains('▲'));
}

#[test]
fn plain_ascii_mode_emits_zero_escape_bytes() {
    let keys = b"j\r \r\r".to_vec();
    let terminal = pipe_terminal(TermColor::Never, 60);
    let options = PromptOptions::new()
        .color(ColorMode::Never)
        .box_chars(BoxChars::Ascii)
        .hints(HintVisibility::Hidden)
        .width(60);
    let mut session = PromptSession::with_io(Cursor::new(keys), Vec::new(), terminal, options);

    session.intro("setup", None).expect("intro");
    let doc = Document::new().fields(Fields::new().row("mode", "ascii"));
    session.document("Summary", &doc).expect("doc");

    let picked = session
        .ask(Select::new(
            "Format",
            vec![Choice::new("a", "alpha"), Choice::new("b", "beta")],
        ))
        .expect("select");
    assert_eq!(picked, "beta");

    let multi = session
        .ask(MultiSelect::new(
            "Tags",
            vec![Choice::new(1, "one").preselected()],
        ))
        .expect("multiselect");
    assert!(multi.is_empty());

    let ok = session
        .ask(
            Confirm::new("Proceed?")
                .default_no()
                .labels("Proceed", "Abort"),
        )
        .expect("confirm");
    assert!(!ok);

    session
        .outro_cancel("Aborted by user")
        .expect("outro_cancel");

    let output = String::from_utf8(session.into_writer()).expect("valid utf-8");
    assert!(!output.contains('\x1b'));
    assert!(output.contains("+  Summary"));
    assert!(output.contains("(none)"));
    assert!(output.contains("Abort"));
    assert!(output.contains("Aborted by user"));
}

#[test]
fn form_supports_conditional_steps_and_backtab_navigation() {
    #[derive(Debug, Default, Eq, PartialEq)]
    struct State {
        publish: bool,
        registry: String,
        tag: String,
    }

    // Step 1 (Confirm publish, default No): Enter -> false (Step 2 skipped!)
    // Step 3 (Input tag): Shift+Tab (\x1b[Z) -> goes back directly to Step 1!
    // Step 1 again: Right (Yes), Enter -> true (Step 2 is now enabled!)
    // Step 2 (Select registry): Down -> Enter ("npm")
    // Step 3 (Input tag): default "v0.1.0", Enter -> "v0.1.0"
    let keys = b"\r\x1b[Z\x1b[C\r\x1b[B\r\r".to_vec();
    let terminal = pipe_terminal(TermColor::Never, 72);
    let options = PromptOptions::new().color(ColorMode::Never).width(72);
    let mut session = PromptSession::with_io(Cursor::new(keys), Vec::new(), terminal, options);

    let result = Form::new(State::default())
        .ask_step(
            |state: &State| {
                let confirm = Confirm::new("Publish package?");
                if state.publish { confirm.default_yes() } else { confirm.default_no() }
            },
            |state, value| state.publish = value,
        )
        .ask_step_when(
            |state| state.publish,
            |_| {
                Select::new(
                    "Registry",
                    vec![
                        Choice::new("crates.io", "crates.io"),
                        Choice::new("npm", "npm"),
                    ],
                )
            },
            |state, value| state.registry = value.to_owned(),
        )
        .ask_step(
            |_| Input::new("Release tag").default_text("v0.1.0"),
            |state, value| state.tag = value,
        )
        .run(&mut session)
        .expect("form completes");

    assert_eq!(
        result,
        State {
            publish: true,
            registry: "npm".to_owned(),
            tag: "v0.1.0".to_owned(),
        }
    );

    let output = String::from_utf8(session.into_writer()).expect("valid utf-8");
    assert!(output.contains("(1/2)"));
    assert!(output.contains("(2/2)"));
    assert!(output.contains("(2/3)"));
    assert!(output.contains("(3/3)"));
    assert!(output.contains("shift+tab back"));
}

#[test]
fn form_custom_step_and_cancellation() {
    let keys = b"\x1b".to_vec();
    let terminal = pipe_terminal(TermColor::Never, 60);
    let mut session = PromptSession::with_io(
        Cursor::new(keys),
        Vec::new(),
        terminal,
        PromptOptions::new(),
    );

    let err = Form::new(0usize)
        .step(|state, _session, meta: StepMeta| {
            assert_eq!(meta.index(), 1);
            assert_eq!(meta.total(), 2);
            assert!(!meta.allow_back());
            *state += 1;
            Ok(StepNav::Next)
        })
        .ask_step(
            |_| Confirm::new("Continue?"),
            |state, yes| {
                if yes {
                    *state += 1;
                }
            },
        )
        .run(&mut session)
        .expect_err("escape cancels form");

    assert_eq!(err, PromptError::Cancelled);
    assert_eq!(err.io_failure(), None);
}

#[test]
fn scrolling_viewport_toggle_all_and_input_line_editing() {
    // Select across 10 items with max_visible = 4: PageDown -> End -> Up ->
    // Home -> Down -> Enter (index 1) MultiSelect across 6 items with
    // max_visible = 3: 'a' (select all), 'a' (clear all), End, Space -> item 5
    // Input with initial "hello world": Ctrl+W ("hello "), type "rust", Ctrl+U,
    // type "ok", Enter -> "ok"
    let mut keys = Vec::new();
    keys.extend_from_slice(b"\x1b[6~\x1b[F\x1b[A\x1b[H\x1b[B\r");
    keys.extend_from_slice(b"aa\x1b[F \r");
    keys.extend_from_slice(b"\x17rust\x15ok\r");

    let terminal = pipe_terminal(TermColor::Never, 64);
    let options = PromptOptions::new()
        .color(ColorMode::Never)
        .max_visible(3)
        .width(64);
    let mut session = PromptSession::with_io(Cursor::new(keys), Vec::new(), terminal, options);

    let items: Vec<Choice<usize>> = (0..10)
        .map(|idx| Choice::new(idx, format!("item-{idx}")))
        .collect();
    let picked = session
        .ask(Select::new("Pick one", items).hint("custom hint"))
        .expect("select");
    assert_eq!(picked, 1);

    let multi_items: Vec<Choice<usize>> = (0..6)
        .map(|idx| Choice::new(idx, format!("opt-{idx}")))
        .collect();
    let selected = session
        .ask(MultiSelect::new("Pick many", multi_items).hint("multi hint"))
        .expect("multiselect");
    assert_eq!(selected, [5]);

    let edited = session
        .ask(Input::new("Value").initial("hello world").hint("edit hint"))
        .expect("input");
    assert_eq!(edited, "ok");

    let output = String::from_utf8(session.into_writer()).expect("valid utf-8");
    assert!(output.contains("more"));
    assert!(output.contains("custom hint"));
    assert!(output.contains("multi hint"));
    assert!(output.contains("edit hint"));
}

#[test]
fn theme_glyph_presets_and_error_variants() {
    let cliclack = PromptGlyphs::cliclack()
        .intro("┌")
        .rail("│")
        .rail_end("└")
        .active("◆")
        .done("◇")
        .warning("!")
        .error("■")
        .note("◇")
        .radio_on("●")
        .radio_off("○")
        .check_on("■")
        .check_off("□")
        .separator("·")
        .mask('*');
    assert_eq!(cliclack.mask_char(), '*');

    let magenta = Style::new().fg_color(Some(AnsiColor::Magenta.into()));
    let custom_theme = PromptTheme::from_theme(Theme::new())
        .pill(magenta)
        .accent(magenta)
        .done(magenta)
        .warning(magenta)
        .error(magenta)
        .rail(magenta)
        .muted(magenta)
        .title(magenta)
        .value(magenta)
        .focused(magenta)
        .cursor(magenta);
    assert_eq!(custom_theme.pill_style(), magenta);
    assert_eq!(custom_theme.cursor_style(), magenta);

    let options = PromptOptions::new()
        .theme(Theme::new())
        .prompt_theme(custom_theme)
        .glyphs(cliclack)
        .render_options(RenderOptions::new(ColorMode::Never));
    assert_eq!(options.resolved_prompt_theme(), custom_theme);

    let choice = Choice::new(42u8, "answer");
    assert_eq!(choice.into_value(), 42u8);

    // Non-interactive stderr check (under cargo test, stdin/stderr are piped).
    assert_eq!(
        PromptSession::stderr(PromptOptions::new()).unwrap_err(),
        PromptError::NotInteractive
    );

    // Empty choices return EmptyChoices cleanly without panicking.
    let terminal = pipe_terminal(TermColor::Never, 60);
    let mut session = PromptSession::with_io(
        Cursor::new(Vec::<u8>::new()),
        Vec::new(),
        terminal,
        PromptOptions::new(),
    );
    assert_eq!(
        session
            .ask(Select::<u8>::new("Empty", Vec::new()))
            .unwrap_err(),
        PromptError::EmptyChoices
    );
    assert_eq!(
        session
            .ask(MultiSelect::<u8>::new("Empty multi", Vec::new()))
            .unwrap_err(),
        PromptError::EmptyChoices
    );

    // I/O errors preserve ErrorKind via io_failure().
    let mut failing = PromptSession::with_io(
        Cursor::new(b"\r".to_vec()),
        FailingWriter(ErrorKind::BrokenPipe),
        terminal,
        PromptOptions::new(),
    );
    let io_err = failing.intro("test", None).unwrap_err();
    assert_eq!(io_err, PromptError::Io(ErrorKind::BrokenPipe));
    assert_eq!(io_err.io_failure(), Some(ErrorKind::BrokenPipe));
    assert!(io_err.to_string().contains("prompt terminal I/O failed"));
}

#[test]
fn custom_widget_runs_through_prompt_session() {
    struct CounterWidget {
        count: u8,
    }

    impl Widget for CounterWidget {
        type Output = u8;

        fn render_active(&self, ctx: &FrameContext<'_>) -> Vec<Line> {
            let mut row = ctx.active_rail_prefix(RailTone::Active);
            row.push(Span::new(
                format!("count = {}", self.count),
                ctx.theme().value_style(),
            ));
            vec![
                ctx.header_active("Counter", None, RailTone::Active),
                row,
                ctx.active_blank_rail(RailTone::Active),
            ]
        }

        fn render_submitted(&self, ctx: &FrameContext<'_>, value: &Self::Output) -> Vec<Line> {
            ctx.committed_summary("Counter", &value.to_string(), ValueTone::Normal)
        }

        fn render_cancelled(&self, ctx: &FrameContext<'_>) -> Vec<Line> {
            ctx.cancelled_summary("Counter")
        }

        fn handle_key(
            &mut self,
            key: Key,
            _navigation: NavigationMode,
        ) -> WidgetStep<Self::Output> {
            match key {
                Key::Char('+') => {
                    self.count = self.count.saturating_add(1);
                    WidgetStep::Continue
                }
                Key::Enter => WidgetStep::Submit(self.count),
                _ => WidgetStep::Cancel,
            }
        }
    }

    let terminal = pipe_terminal(TermColor::Never, 50);
    let mut session = PromptSession::with_io(
        Cursor::new(b"+++\r".to_vec()),
        Vec::new(),
        terminal,
        PromptOptions::new(),
    );
    let result = session
        .ask(CounterWidget { count: 0 })
        .expect("custom widget submits");
    assert_eq!(result, 3);
}
