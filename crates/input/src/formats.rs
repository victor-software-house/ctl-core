//! The registry of input formats, and the process default an input takes it
//! from.

#[cfg(any(feature = "json", feature = "jsonc"))]
pub(crate) mod json;
#[cfg(any(feature = "json", feature = "jsonc"))]
pub(crate) mod json_format;
#[cfg(feature = "toml")]
pub(crate) mod toml_format;
#[cfg(feature = "yaml")]
pub(crate) mod yaml_format;

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

use super::error::input_error::read_text;
use super::format::Format;
use super::{Input, InputError};

/// Directory under a repository root where CLI configuration files live.
pub const CONFIG_DIR: &str = ".config";

/// The input formats a CLI reads, in the order they were registered.
///
/// [`Self::builtin`] holds `toml`, `yaml`, `jsonc` and then `json`, each with
/// its feature. A CLI adds a format, replaces a built-in of the same name, or
/// removes one, then installs the set with [`set_default_formats`]. Every
/// builder takes and returns `self`, as ctl-core's output registry does.
///
/// ```
/// # #[cfg(all(feature = "toml", feature = "yaml", feature = "jsonc", feature = "json"))]
/// # {
/// use ctl_input::Formats;
///
/// let formats = Formats::builtin()
///     .remove("yaml")
///     .remove("jsonc")
///     .remove("json");
/// assert_eq!(formats.names().collect::<Vec<_>>(), ["toml"]);
/// # }
/// ```
#[derive(Clone)]
pub struct Formats {
    registered: Vec<&'static dyn Format>,
}

impl Formats {
    /// `toml` with the `toml` feature, then `yaml` with `yaml`, then `jsonc`
    /// with `jsonc`, then `json` with `json`.
    #[must_use]
    pub fn builtin() -> Self {
        let formats = Self::empty();
        #[cfg(feature = "toml")]
        let formats = formats.add(&super::format::TOML);
        #[cfg(feature = "yaml")]
        let formats = formats.add(&super::format::YAML);
        #[cfg(feature = "jsonc")]
        let formats = formats.add(&super::format::JSONC);
        #[cfg(feature = "json")]
        let formats = formats.add(&super::format::JSON);
        formats
    }

    /// No format: [`Self::of`] refuses every extension.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            registered: Vec::new(),
        }
    }

    /// Register `format`, or replace the registered format of the same name.
    /// A replacement keeps its place in the list.
    #[must_use]
    #[expect(
        clippy::should_implement_trait,
        reason = "a builder named for what it does, as `remove` is; `Add` has no meaning here"
    )]
    pub fn add(mut self, format: &'static dyn Format) -> Self {
        let name = format.name();
        match self.registered.iter_mut().find(|held| held.name() == name) {
            Some(held) => *held = format,
            None => self.registered.push(format),
        }
        self
    }

    /// Take the format called `name` out.
    #[must_use]
    pub fn remove(mut self, name: &str) -> Self {
        self.registered.retain(|held| held.name() != name);
        self
    }

    /// The registered format called `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&'static dyn Format> {
        self.registered
            .iter()
            .copied()
            .find(|format| format.name() == name)
    }

    /// The registered names, in the order registered.
    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.registered.iter().map(|format| format.name())
    }

    /// The registered format that reads a file's extension, compared without
    /// regard to case: with the built-ins, `.toml` is TOML, `.yaml` and `.yml`
    /// are YAML, `.jsonc` is JSONC, and `.json` is JSON.
    ///
    /// # Errors
    ///
    /// An [`InputError`] with no line for any other extension or none, naming
    /// the extension and the accepted ones. One naming the feature for a
    /// built-in extension whose feature is off.
    pub fn of(&self, path: &Path) -> Result<&'static dyn Format, InputError> {
        let name = path.display().to_string();
        let extension = path
            .extension()
            .map(|extension| extension.to_string_lossy().to_ascii_lowercase());
        let found = extension.as_deref().and_then(|extension| {
            self.registered
                .iter()
                .copied()
                .find(|format| format.extensions().contains(&extension))
        });
        if let Some(format) = found {
            return Ok(format);
        }
        let accepted = self.accepted();
        match extension.as_deref() {
            #[cfg(not(feature = "yaml"))]
            Some(yaml @ ("yaml" | "yml")) => Err(InputError::whole(
                name,
                format!("`.{yaml}` needs ctl-core's input-yaml feature; {accepted}"),
            )),
            #[cfg(not(feature = "json"))]
            Some("json") => Err(InputError::whole(
                name,
                format!("`.json` needs ctl-core's input-json feature; {accepted}"),
            )),
            #[cfg(not(feature = "jsonc"))]
            Some("jsonc") => Err(InputError::whole(
                name,
                format!("`.jsonc` needs ctl-core's input-jsonc feature; {accepted}"),
            )),
            #[cfg(not(feature = "toml"))]
            Some("toml") => Err(InputError::whole(
                name,
                format!("`.toml` needs ctl-core's input-toml feature; {accepted}"),
            )),
            Some(other) => Err(InputError::whole(
                name,
                format!("unsupported extension .{other}; {accepted}"),
            )),
            None => Err(InputError::whole(
                name,
                format!("no file extension; {accepted}"),
            )),
        }
    }

    /// Read a file with the format this registry has for its extension. The
    /// extension is checked before the file is read, so a file no registered
    /// format reads is refused without being opened.
    ///
    /// [`Input::open`] does the same through the registry the process uses.
    ///
    /// # Errors
    ///
    /// An [`InputError`] for an extension [`Self::of`] refuses, or with the I/O
    /// failure.
    pub fn open(&self, path: &Path) -> Result<Input, InputError> {
        let format = self.of(path)?;
        let (name, text) = read_text(path)?;
        Ok(Input::new_with_format(name, text, format))
    }

    /// Find the one file named `<stem>.<ext>` inside `dir` across every
    /// registered format extension (and disabled built-in extensions, so a file
    /// whose feature is off reports the missing feature instead of looking
    /// absent).
    ///
    /// Returns `Ok(None)` when no matching file exists.
    ///
    /// # Errors
    ///
    /// An [`InputError`] when two or more matching files exist for `stem`, when
    /// the sole matching file uses a disabled built-in extension, or on an I/O
    /// failure checking existence.
    pub fn discover(&self, dir: &Path, stem: &str) -> Result<Option<PathBuf>, InputError> {
        let mut found = Vec::new();
        for extension in self.probe_extensions() {
            let candidate = dir.join(format!("{stem}.{extension}"));
            match candidate.try_exists() {
                Ok(true) => found.push(candidate),
                Ok(false) => {}
                Err(error) => {
                    return Err(InputError::unread(candidate.display().to_string(), &error));
                }
            }
        }
        match found.as_slice() {
            [] => Ok(None),
            [only] => {
                let _ = self.of(only)?;
                Ok(Some(only.clone()))
            }
            many => {
                let listed: Vec<String> =
                    many.iter().map(|path| path.display().to_string()).collect();
                Err(InputError::whole(
                    dir.join(stem).display().to_string(),
                    format!(
                        "multiple config files found: {}; keep only one",
                        listed.join(", ")
                    ),
                ))
            }
        }
    }

    /// Discover and open `<root>/.config/<stem>.<ext>` through this registry.
    ///
    /// When no file matches, the returned error keeps
    /// [`io::ErrorKind::NotFound`](std::io::ErrorKind::NotFound) on
    /// [`InputError::io_failure`] and names the default path
    /// `<root>/.config/<stem>.<default_ext>` alongside the accepted extensions.
    ///
    /// # Errors
    ///
    /// An [`InputError`] when no matching file exists, when multiple matching
    /// files exist, when the sole match requires a disabled feature, or when
    /// reading fails.
    pub fn open_config(&self, root: &Path, stem: &str) -> Result<Input, InputError> {
        let dir = root.join(CONFIG_DIR);
        if let Some(path) = self.discover(&dir, stem)? {
            return self.open(&path);
        }
        Err(self.not_found_error(&dir, stem))
    }

    pub(crate) fn not_found_error(&self, dir: &Path, stem: &str) -> InputError {
        let default_extension = self
            .registered
            .first()
            .and_then(|format| format.extensions().first().copied())
            .unwrap_or("toml");
        let expected = dir.join(format!("{stem}.{default_extension}"));
        let accepted = self.accepted();
        InputError::not_found(
            expected.display().to_string(),
            format!("config file not found; {accepted}"),
        )
    }

    fn probe_extensions(&self) -> Vec<&'static str> {
        let mut extensions: Vec<&'static str> = Vec::new();
        for extension in self
            .registered
            .iter()
            .flat_map(|format| format.extensions().iter().copied())
        {
            if !extensions.contains(&extension) {
                extensions.push(extension);
            }
        }
        #[cfg(not(feature = "toml"))]
        if !extensions.contains(&"toml") {
            extensions.push("toml");
        }
        #[cfg(not(feature = "yaml"))]
        for extension in ["yaml", "yml"] {
            if !extensions.contains(&extension) {
                extensions.push(extension);
            }
        }
        #[cfg(not(feature = "json"))]
        if !extensions.contains(&"json") {
            extensions.push("json");
        }
        #[cfg(not(feature = "jsonc"))]
        if !extensions.contains(&"jsonc") {
            extensions.push("jsonc");
        }
        extensions
    }

    /// What a refusal tells a person to name the file: every registered
    /// extension, sorted, as `*.ext`.
    pub(crate) fn accepted(&self) -> String {
        let mut extensions: Vec<String> = Vec::new();
        for extension in self
            .registered
            .iter()
            .flat_map(|format| format.extensions())
        {
            let entry = format!("*.{extension}");
            let at = extensions.partition_point(|held| *held < entry);
            extensions.insert(at, entry);
        }
        match extensions.as_slice() {
            [] => "no format is registered".to_owned(),
            [only] => format!("name the file {only}"),
            [first, second] => format!("name the file {first} or {second}"),
            [rest @ .., last] => {
                let mut listed = String::new();
                for extension in rest {
                    listed.push_str(extension);
                    listed.push_str(", ");
                }
                format!("name the file {listed}or {last}")
            }
        }
    }
}

/// Names the registered formats: a format has no `Debug`.
impl fmt::Debug for Formats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Formats")
            .field("names", &self.names().collect::<Vec<_>>())
            .finish()
    }
}

static PROCESS: RwLock<Option<Formats>> = RwLock::new(None);

/// Set the process-wide registry, which [`Input::open`] reads through. Without
/// a call, the process uses [`Formats::builtin`]. [`Formats::open`] reads
/// through a registry of the caller's instead.
pub fn set_default_formats(formats: Formats) {
    *PROCESS.write().unwrap_or_else(PoisonError::into_inner) = Some(formats);
}

/// The registry [`Input::open`] reads through: what [`set_default_formats`]
/// installed, or else [`Formats::builtin`].
///
/// A caller that reads a file with a format it picked by name uses it to find
/// that name, so it accepts what `Input::open` accepts.
#[must_use]
pub fn default_formats() -> Formats {
    PROCESS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_else(Formats::builtin)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The process default is global, so this is the one test that sets it.
    #[test]
    fn the_process_default_replaces_the_builtin_registry() {
        let builtin = default_formats().names().count();
        assert!(builtin > 0, "without a call the process uses the built-ins");
        set_default_formats(Formats::empty());
        assert_eq!(default_formats().names().count(), 0);
        set_default_formats(Formats::builtin());
        assert_eq!(default_formats().names().count(), builtin);
    }
}
