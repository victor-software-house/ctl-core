use std::io::{self, Write as _};

use crate::{
    document::{Document, Text},
    format::{FormatName, Output, RecordWriter, Sink, stream::Each},
    model::ErrorBody,
};

/// How a result becomes output: one implementation per `--format` name.
///
/// ctl-core's own formats, [`PRETTY`](crate::format::PRETTY),
/// [`JSON`](crate::format::JSON), [`TSV`](crate::format::TSV),
/// [`CSV`](crate::format::CSV), and [`MARKDOWN`](crate::format::MARKDOWN),
/// implement it and nothing more, so a CLI's format can do whatever they do.
/// A CLI declares its format as a `static` and registers a reference on
/// [`Formats`](crate::format::Formats). A [`View`](crate::view::View) holds
/// that reference, never the format, so it stays `Copy`.
///
/// The trait takes no type parameter and has no generic method, so a registry
/// can hold formats chosen at run time. A format reads the result through
/// [`Output`], which offers its serialized face and its document, and writes
/// through [`Sink`], which carries the stream's decisions. It never reads the
/// terminal itself.
///
/// `Sync` is required so a `static` implementation is allowed and a view that
/// holds a reference stays `Send` and `Sync`.
pub trait Format: Sync {
    /// The `--format` value that selects this format, such as `tsv`.
    fn name(&self) -> FormatName;

    /// One line that says what the format writes, for help and completion.
    fn about(&self) -> &'static str;

    /// The long flag that selects this format without `--format`, such as
    /// `json` for `--json`. The default is none.
    fn shorthand(&self) -> Option<&'static str> {
        None
    }

    /// Whether the output is for programs: it never carries an escape
    /// sequence, and `--quiet` does not hide it when a flag, a shorthand, or a
    /// variable named it. The default is `true`.
    fn machine(&self) -> bool {
        true
    }

    /// Write one whole result to `sink`.
    ///
    /// # Errors
    ///
    /// Returns the error from serializing the result or from writing it.
    fn write(&self, output: &Output<'_>, sink: &mut Sink<'_>) -> io::Result<()>;

    /// The writer for a run under `--stream`, which writes each record when
    /// the command produces it.
    ///
    /// The default writer calls [`Self::write`] for each record and writes
    /// nothing between records or at the end, so a format that has no stream
    /// form of its own streams as it writes a whole result. A format
    /// overrides this to write records differently, such as `json`, which
    /// writes each record compact on its own line. The writer owns `sink` and
    /// is dropped when the stream ends.
    fn stream<'s>(&'s self, sink: Sink<'s>) -> Box<dyn RecordWriter + 's> {
        Box::new(Each::new(self, sink))
    }

    /// Write a failure that has no typed result, such as a parse error or an
    /// error the handler returned. The default is `{bin}: {text}` laid out as
    /// a document, as `pretty` writes it, where `text` is
    /// [`ErrorBody::text`] when the failure has one and `message` when it
    /// does not. Lines wrap to width on an interactive terminal or explicit
    /// width and stay unwrapped when stderr is piped or redirected.
    ///
    /// # Errors
    ///
    /// Returns the error from writing it.
    fn write_error(&self, error: &ErrorBody, sink: &mut Sink<'_>) -> io::Result<()> {
        #[cfg(feature = "diagnostics")]
        if let Some((diagnostic, config)) = error.diagnostic() {
            let text = sink.render_diagnostic(diagnostic, config);
            return sink.write_all(text.as_bytes());
        }
        write_default_error(error, sink)
    }
}

/// Write a non-diagnostic [`ErrorBody`] as `{bin}: {text}`.
pub(crate) fn write_default_error(error: &ErrorBody, sink: &mut Sink<'_>) -> io::Result<()> {
    let document = Document::new().paragraph(
        Text::new()
            .error(error.bin.as_str())
            .text(": ")
            .text(error.text().unwrap_or(error.message.as_str())),
    );
    let text = sink.render_error(&document);
    sink.write_all(text.as_bytes())
}
