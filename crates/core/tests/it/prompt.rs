//! Integration tests for `ctl_core::prompt`: widgets, rail rendering,
//! embedded documents, forms, presets, colour/plain parity, custom widgets,
//! cursor recovery, and error handling.

use std::io::{self, Cursor, Error as IoError, ErrorKind, Write};

use ctl_core::Theme;
use ctl_core::color::ColorMode;
use ctl_core::document::{Document, Fields, Notice, NoticeLevel, Table};
use ctl_core::prompt::{
    Choice, Confirm, DEFAULT_MAX_VISIBLE, Form, FrameContext, HintVisibility, Input, MultiSelect,
    NavigationMode, Password, PromptError, PromptGlyphs, PromptOptions, PromptSession, PromptTheme,
    RailTone, Select, StepMeta, StepNav, ValueTone, Widget, WidgetStep,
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

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            let _ = chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        } else if ch != '\r' {
            out.push(ch);
        }
    }
    out
}

fn committed_pairs<'a>(text: &'a str, done_prefix: &str) -> Vec<(&'a str, &'a str)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut pairs = Vec::new();
    for pair in lines.windows(2) {
        if pair[0].starts_with(done_prefix) {
            pairs.push((pair[0], pair[1]));
        }
    }
    pairs
}

#[derive(Debug)]
struct FailingWriter(ErrorKind);

impl Write for FailingWriter {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(IoError::new(self.0, "broken writer"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(IoError::new(self.0, "broken flush"))
    }
}

#[derive(Debug)]
struct FailOnWrite {
    fail_on: usize,
    writes: usize,
    captured: Vec<u8>,
}

impl Write for FailOnWrite {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writes += 1;
        if self.writes == self.fail_on {
            return Err(IoError::new(ErrorKind::BrokenPipe, "write failed"));
        }
        self.captured.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn full_session_with_document_and_selection_widgets() {
    let mut keys = Vec::new();
    keys.extend_from_slice(b"\x1b[B\r");
    keys.extend_from_slice(b"\r \x1b[B \x1b[B \r \r");
    keys.extend_from_slice(b"\x1b[Dy\r");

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

    session
        .outro("Configuration written")
        .expect("outro writes");

    let output = String::from_utf8(session.into_writer()).expect("valid utf-8");
    let plain = strip_ansi(&output);
    assert_ne!(output, plain);
    assert_eq!(plain.lines().next(), Some("┌   ver init   v0.10.0"));
    assert_eq!(plain.lines().last(), Some("└  ✔  Configuration written"));
    assert_eq!(plain.matches('▲').count(), 0);

    let card_titles: Vec<&str> = plain
        .lines()
        .filter(|line| line.starts_with("◇  "))
        .map(|line| line.split(" ─").next().unwrap_or(line))
        .collect();
    assert_eq!(card_titles, ["◇  Tip", "◇  Detected repository"]);

    let warnings: Vec<&str> = plain
        .lines()
        .filter(|line| line.starts_with("│  !  "))
        .collect();
    assert_eq!(
        warnings,
        [
            "│  !  select at least 1 item",
            "│  !  select at most 2 items"
        ]
    );

    assert_eq!(
        committed_pairs(&plain, "✔  "),
        [
            ("✔  Config format", "│  YAML"),
            ("✔  Release targets", "│  linux-x64, macos-arm64"),
            ("✔  Write changes?", "│  Yes"),
        ]
    );
}

#[test]
fn input_and_password_widgets_mask_and_validate() {
    let mut keys = Vec::new();
    keys.extend_from_slice(b"\rorg/repo\x1b[D\x1b[D\x7fX\x1b[F\r");
    keys.extend_from_slice(b"\rs3cr3t\r");

    let terminal = test_terminal(TermColor::Always, 76);
    let options = PromptOptions::new().color(ColorMode::Always).width(76);
    let mut session = PromptSession::with_io(Cursor::new(keys), Vec::new(), terminal, options);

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

    let output = String::from_utf8(session.into_writer()).expect("valid utf-8");
    let plain = strip_ansi(&output);
    assert_eq!(plain.matches('▲').count(), 0);
    assert_eq!(plain.matches("s3cr3t").count(), 0);
    assert_eq!(output.matches("\u{1b}[7m").count(), 0);
    assert!(output.contains("\u{1b}[2A\r\u{1b}[3C\u{1b}[?25h"));

    let warnings: Vec<&str> = plain
        .lines()
        .filter(|line| line.starts_with("│  !  "))
        .collect();
    assert_eq!(
        warnings,
        ["│  !  expected owner/repo", "│  !  token too short"]
    );

    assert_eq!(
        committed_pairs(&plain, "✔  "),
        [
            ("✔  Repository slug", "│  org/rXpo"),
            ("✔  Registry token", "│  (hidden)"),
        ]
    );
}

#[test]
fn narrow_input_scrolls_horizontally_and_select_aligns_hints() {
    let mut keys = Vec::new();
    keys.extend_from_slice(b"abcdefghijklmnopqrstuvwxyz0123456789");
    for _ in 0..10 {
        keys.extend_from_slice(b"\x1b[D");
    }
    keys.extend_from_slice(b"\r\r");

    let terminal = test_terminal(TermColor::Never, 24);
    let options = PromptOptions::new().color(ColorMode::Never).width(24);
    let mut session = PromptSession::with_io(Cursor::new(keys), Vec::new(), terminal, options);

    let long = session
        .ask(Input::new("Token"))
        .expect("narrow input succeeds");
    assert_eq!(long, "abcdefghijklmnopqrstuvwxyz0123456789");

    let picked = session
        .ask(Select::new(
            "Publisher",
            vec![
                Choice::new("a", "a").hint("short"),
                Choice::new("long", "longer").hint("aligned"),
                Choice::new("clip", "clip").hint("very long descriptive explanation"),
            ],
        ))
        .expect("aligned select succeeds");
    assert_eq!(picked, "a");

    let output = String::from_utf8(session.into_writer()).expect("valid utf-8");
    let plain = strip_ansi(&output);
    let scrolled_mid = plain
        .lines()
        .rfind(|line| line.starts_with("│  ‹") && line.ends_with('›'));
    assert_eq!(scrolled_mid, Some("│  ‹opqrstuvwxyz0123456›"));

    let choice_rows: Vec<&str> = plain
        .lines()
        .filter(|line| line.starts_with("│  ● ") || line.starts_with("│  ○ "))
        .collect();
    assert_eq!(
        choice_rows,
        [
            "│  ● a       · short",
            "│  ○ longer  · aligned",
            "│  ○ clip    · very lon…",
        ]
    );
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
    assert_eq!(picked, "b");

    let multi = session
        .ask(MultiSelect::new(
            "Tags",
            vec![Choice::new(1, "one").preselected()],
        ))
        .expect("multiselect");
    assert_eq!(multi, [0i32; 0]);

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
    assert_eq!(output, strip_ansi(&output));
    assert!(output.is_ascii());
    assert_eq!(output.lines().next(), Some("+   setup "));
    assert_eq!(output.lines().last(), Some("+  x  Aborted by user"));
    assert_eq!(
        committed_pairs(&output, "v  "),
        [
            ("v  Format", "|  beta"),
            ("v  Tags", "|  (none)"),
            ("v  Proceed?", "|  Abort"),
        ]
    );
}

#[test]
fn ascii_mode_renders_ascii_hints_and_scroll_markers() {
    let ascii_hints_options = PromptOptions::new()
        .color(ColorMode::Never)
        .box_chars(BoxChars::Ascii)
        .max_visible(2)
        .width(44);
    let mut ascii_session = PromptSession::with_io(
        Cursor::new(b"jj\r\r\r\r\r".to_vec()),
        Vec::new(),
        pipe_terminal(TermColor::Never, 44),
        ascii_hints_options,
    );
    let _ = ascii_session
        .ask(Select::new(
            "Step",
            vec![
                Choice::new(1, "one").hint("very long ascii hint clipped cleanly"),
                Choice::new(2, "two"),
                Choice::new(3, "three"),
            ],
        ))
        .expect("ascii select");
    let _ = ascii_session
        .ask(MultiSelect::new(
            "Many",
            vec![
                Choice::new(1, "one"),
                Choice::new(2, "two"),
                Choice::new(3, "three"),
            ],
        ))
        .expect("ascii multiselect");
    let _ = ascii_session.ask(Input::new("Name")).expect("ascii input");
    let _ = ascii_session
        .ask(Password::new("Secret"))
        .expect("ascii password");
    let _ = ascii_session
        .ask(Confirm::new("Ship?"))
        .expect("ascii confirm");
    let ascii_output = String::from_utf8(ascii_session.into_writer()).expect("valid utf-8");
    assert!(ascii_output.is_ascii());
    let mut ascii_footers: Vec<&str> = ascii_output
        .lines()
        .filter(|line| line.starts_with("+  "))
        .collect();
    ascii_footers.dedup();
    assert_eq!(
        ascii_footers,
        [
            "+  up/down move - enter select",
            "+  enter confirm",
            "+  left/right toggle - y/n - enter confirm",
        ]
    );
    let wrapped_hints: Vec<&str> = ascii_output
        .lines()
        .filter(|line| line.starts_with("|  up/down move"))
        .collect();
    assert_eq!(wrapped_hints, ["|  up/down move - space toggle - a all"]);
}

#[test]
fn form_supports_conditional_steps_and_backtab_navigation() {
    #[derive(Debug, Default, Eq, PartialEq)]
    struct State {
        publish: bool,
        registry: String,
        tag: String,
    }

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
    let headers: Vec<&str> = output
        .lines()
        .filter(|line| line.starts_with("◆  "))
        .collect();
    assert_eq!(
        headers,
        [
            "◆  Publish package?  (1/2)",
            "◆  Release tag  (2/2)",
            "◆  Publish package?  (1/2)",
            "◆  Publish package?  (1/2)",
            "◆  Registry  (2/3)",
            "◆  Registry  (2/3)",
            "◆  Release tag  (3/3)",
        ]
    );
    let back_hints = output
        .lines()
        .filter(|line| line.ends_with(" · shift+tab back"))
        .count();
    assert_eq!(back_hints, 4);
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
    let mut hints: Vec<&str> = output
        .lines()
        .filter(|line| line.ends_with(" hint"))
        .collect();
    hints.dedup();
    assert_eq!(hints, ["└  custom hint", "└  multi hint", "└  edit hint"]);
    let first_overflow = output.lines().find(|line| line.ends_with(" more"));
    assert_eq!(first_overflow, Some("│  ↓ 7 more"));
}

#[test]
fn theme_glyph_presets_error_variants_and_cursor_recovery() {
    assert_eq!(DEFAULT_MAX_VISIBLE, 8);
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
        .pointer("›")
        .separator("·")
        .mask('*');
    assert_eq!(cliclack.mask_char(), '*');
    assert_eq!(cliclack.pointer_glyph(), "›");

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
        .answer(magenta)
        .focused(magenta);
    let options = PromptOptions::new()
        .theme(Theme::new())
        .prompt_theme(custom_theme)
        .glyphs(cliclack)
        .render_options(RenderOptions::new(ColorMode::Never));
    assert_eq!(options.resolved_prompt_theme(), custom_theme);
    assert_eq!(Choice::new(42u8, "answer").into_answer(), 42u8);

    assert_eq!(
        PromptSession::stderr(PromptOptions::new()).unwrap_err(),
        PromptError::NotInteractive
    );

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

    let mut failing = PromptSession::with_io(
        Cursor::new(b"\r".to_vec()),
        FailingWriter(ErrorKind::BrokenPipe),
        terminal,
        PromptOptions::new(),
    );
    let io_err = failing.intro("test", None).unwrap_err();
    assert_eq!(io_err, PromptError::Io(ErrorKind::BrokenPipe));
    assert_eq!(io_err.io_failure(), Some(ErrorKind::BrokenPipe));

    let tty = test_terminal(TermColor::Never, 60);
    let mut commit_fail = PromptSession::with_io(
        Cursor::new(b"\r".to_vec()),
        FailOnWrite {
            fail_on: 2,
            writes: 0,
            captured: Vec::new(),
        },
        tty,
        PromptOptions::new(),
    );
    assert_eq!(
        commit_fail
            .ask(Confirm::new("Proceed?").default_yes())
            .unwrap_err(),
        PromptError::Io(ErrorKind::BrokenPipe)
    );
    let recovered = String::from_utf8(commit_fail.into_writer().captured).expect("utf-8");
    assert!(
        recovered.starts_with("\u{1b}[?2026h\u{1b}[?25l"),
        "expected synchronised frame start: {recovered:?}"
    );
    assert!(recovered.ends_with("\u{1b}[?25h"));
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
            #[expect(
                clippy::wildcard_enum_match_arm,
                reason = "ctl_term::Key is non-exhaustive"
            )]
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
