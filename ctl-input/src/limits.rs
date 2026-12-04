//! How much a text may hold before [`Input::parse`](super::Input::parse)
//! refuses it, and who decides. The order is on [`Limits`]. Three fields hold
//! a text of every format: `max_reader_input_bytes`, `max_depth`, and
//! `max_nodes`. The others name YAML syntax and exist only with `yaml`,
//! the three replay limits of aliases among them.

use std::cell::RefCell;
use std::fmt;
use std::path::Path;
use std::sync::{PoisonError, RwLock};

use serde::Deserialize;
#[cfg(feature = "yaml")]
use serde_saphyr::Budget;
#[cfg(feature = "yaml")]
use serde_saphyr::options::AliasLimits;

use super::InputError;
use super::config::ConfigLocator;
use super::format::Raise;
use super::formats::Formats;

/// The canonical path where a repository overrides limits, relative to its
/// root: `.config/input.toml` whenever `toml` is enabled, `.config/input.yaml`
/// when only `yaml` is enabled, or `.config/input.json` when only `json` is
/// enabled.
#[cfg(feature = "toml")]
pub const REPO_FILE: &str = ".config/input.toml";

/// The canonical path where a repository overrides limits, relative to its
/// root.
#[cfg(all(not(feature = "toml"), feature = "yaml"))]
pub const REPO_FILE: &str = ".config/input.yaml";

/// The canonical path where a repository overrides limits, relative to its
/// root.
#[cfg(all(not(feature = "toml"), not(feature = "yaml"), feature = "json"))]
pub const REPO_FILE: &str = ".config/input.json";

macro_rules! limits {
    (
        shared { $( $(#[$sdoc:meta])* $sfield:ident = $sdefault:ident, )* }
        yaml { $( $(#[$ydoc:meta])* $yfield:ident: $yty:ty, )* }
        replay { $( $(#[$rdoc:meta])* $rfield:ident, )* }
    ) => {
        /// Overrides for the limits a text is held to, one per field. `None`
        /// leaves the field to the next tier.
        ///
        /// Each field is decided on its own, highest first:
        ///
        /// 1. the call: [`Input::limits`](super::Input::limits);
        /// 2. the repository: `limits` in `.config/input.toml` (or another
        ///    enabled format under `.config/input.<ext>`), installed by
        ///    [`use_repo_limits`];
        /// 3. the process: [`set_default_limits`], or `App::input_limits`;
        /// 4. the default: ctl-core's for the three fields every format
        ///    reads, and serde-saphyr's for the YAML-only fields.
        ///
        /// A repository beats the CLI's default because the user owns the
        /// repository, as a user's environment beats the CLI's built-in width.
        ///
        /// The field set follows the enabled format features.
        /// `max_reader_input_bytes`, `max_depth`, and `max_nodes` exist in
        /// every build, and the YAML-only fields exist with `yaml`.
        /// Cargo enables a feature for every crate in a build, so another
        /// crate can add fields to a build of yours. Build a value with
        /// `..Limits::NONE`, as in `Limits { max_depth: Some(8),
        /// ..Limits::NONE }`, and it compiles whatever the build enables.
        ///
        /// `enforce_alias_anchor_ratio` is not here: the ratio check is one
        /// comparison after scanning, so turning it off saves nothing. It
        /// stays on; its multiplier and minimum alias count are overridable.
        #[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
        #[serde(deny_unknown_fields, default)]
        pub struct Limits {
            $( $(#[$sdoc])* pub $sfield: Option<usize>, )*
            $( $(#[$ydoc])* #[cfg(feature = "yaml")] pub $yfield: Option<$yty>, )*
            $( $(#[$rdoc])* #[cfg(feature = "yaml")] pub $rfield: Option<usize>, )*
        }

        impl Limits {
            /// No overrides: every field falls through.
            pub const NONE: Self = Self {
                $( $sfield: None, )*
                $( #[cfg(feature = "yaml")] $yfield: None, )*
                $( #[cfg(feature = "yaml")] $rfield: None, )*
            };

            /// `self`, with each unset field taken from `lower`.
            #[must_use]
            pub fn or(self, lower: &Self) -> Self {
                Self {
                    $( $sfield: self.$sfield.or(lower.$sfield), )*
                    $( #[cfg(feature = "yaml")] $yfield: self.$yfield.or(lower.$yfield), )*
                    $( #[cfg(feature = "yaml")] $rfield: self.$rfield.or(lower.$rfield), )*
                }
            }

            /// serde-saphyr's settings for these limits. An unset shared
            /// field takes ctl-core's default, and an unset YAML-only field
            /// takes serde-saphyr's.
            #[cfg(feature = "yaml")]
            pub(super) fn budget(&self) -> Budget {
                let bounds = self.bounds();
                let mut budget = Budget::default();
                budget.max_reader_input_bytes = Some(bounds.input_bytes);
                budget.max_depth = bounds.depth;
                budget.max_nodes = bounds.nodes;
                $( if let Some(value) = self.$yfield {
                    budget.$yfield = value;
                } )*
                budget
            }

            /// serde-saphyr's alias replay limits for these limits. An unset
            /// field takes serde-saphyr's default.
            #[cfg(feature = "yaml")]
            pub(super) fn alias_limits(&self) -> AliasLimits {
                let mut limits = AliasLimits::default();
                $( if let Some(value) = self.$rfield {
                    limits.$rfield = value;
                } )*
                limits
            }

            /// Each set field that is looser than its default.
            fn loosened(&self, file: &str) -> Vec<Loosened> {
                let mut loosened = Vec::new();
                $( if let Some(value) = self.$sfield
                    && value > Self::$sdefault
                {
                    loosened.push(Loosened {
                        file: file.to_owned(),
                        field: stringify!($sfield),
                        value: value.to_string(),
                        default: Self::$sdefault.to_string(),
                    });
                } )*
                #[cfg(feature = "yaml")]
                {
                    let default = Budget::default();
                    $( if let Some(value) = self.$yfield
                        && value > default.$yfield
                    {
                        loosened.push(Loosened {
                            file: file.to_owned(),
                            field: stringify!($yfield),
                            value: value.to_string(),
                            default: default.$yfield.to_string(),
                        });
                    } )*
                    let default = AliasLimits::default();
                    $( if let Some(value) = self.$rfield
                        && value > default.$rfield
                    {
                        loosened.push(Loosened {
                            file: file.to_owned(),
                            field: stringify!($rfield),
                            value: value.to_string(),
                            default: default.$rfield.to_string(),
                        });
                    } )*
                }
                loosened
            }
        }
    };
}

limits! {
    shared {
        /// Bytes of input text. Also checked for text already in memory.
        max_reader_input_bytes = DEFAULT_MAX_READER_INPUT_BYTES,
        /// Nesting of YAML sequences and mappings, of TOML arrays and
        /// tables, or of JSON arrays and objects, with the root table or
        /// container as 1. Raising it far above its default lets a deep text
        /// overflow the stack in any format, because dropping or deserializing
        /// the tree recurses once per level.
        max_depth = DEFAULT_MAX_DEPTH,
        /// YAML sequences, mappings, and scalars in total; in TOML, the root
        /// table and every table, array, and value; in JSON, every array,
        /// object, and value, with no count of keys.
        max_nodes = DEFAULT_MAX_NODES,
    }
    yaml {
        /// Comment events buffered while resolving an ambiguous entry.
        max_buffered_comment_events: usize,
        /// Characters scanned to resolve a simple key.
        simple_key_max_lookahead: usize,
        /// Simultaneously nested flow collections.
        flow_nesting_limit: usize,
        /// Parser events in total.
        max_events: usize,
        /// Alias (`*ref`) events.
        max_aliases: usize,
        /// Distinct anchor (`&anchor`) definitions.
        max_anchors: usize,
        /// Event copies retained for anchors.
        max_recorded_anchor_events: usize,
        /// Bytes of string payload retained for anchors.
        max_recorded_anchor_bytes: usize,
        /// Nested expansions in one property interpolation.
        max_property_expansion_depth: usize,
        /// Bytes inspected across all property interpolation.
        max_total_property_interpolation_work: usize,
        /// Nesting of `!include`.
        max_inclusion_depth: u32,
        /// YAML documents in one text.
        max_documents: usize,
        /// Bytes of scalar text in total.
        max_total_scalar_bytes: usize,
        /// Bytes of comment text in total.
        max_total_comment_bytes: usize,
        /// Merge keys (`<<`). ctl-core refuses merge keys whatever this says.
        max_merge_keys: usize,
        /// Aliases allowed before the alias-to-anchor ratio applies.
        alias_anchor_min_aliases: usize,
        /// How many aliases each anchor may have once the ratio applies.
        alias_anchor_ratio_multiplier: usize,
    }
    replay {
        /// Events the aliases of a text replay in total, nested aliases
        /// included.
        max_total_replayed_events,
        /// Nesting of aliases inside aliases.
        max_replay_stack_depth,
        /// Times one anchor may be used through an alias.
        max_alias_expansions_per_anchor,
    }
}

impl Limits {
    /// `max_reader_input_bytes` when no tier sets it: 256 MiB.
    pub const DEFAULT_MAX_READER_INPUT_BYTES: usize = 256 * 1024 * 1024;
    /// `max_depth` when no tier sets it.
    pub const DEFAULT_MAX_DEPTH: usize = 64;
    /// `max_nodes` when no tier sets it.
    pub const DEFAULT_MAX_NODES: usize = 250_000;

    /// The three limits every format reads, with ctl-core's default for each
    /// unset field.
    pub(super) fn bounds(&self) -> Bounds {
        Bounds {
            input_bytes: self
                .max_reader_input_bytes
                .unwrap_or(Self::DEFAULT_MAX_READER_INPUT_BYTES),
            depth: self.max_depth.unwrap_or(Self::DEFAULT_MAX_DEPTH),
            nodes: self.max_nodes.unwrap_or(Self::DEFAULT_MAX_NODES),
        }
    }
}

/// The three limits every format reads, as they are in force.
#[derive(Clone, Copy)]
pub(super) struct Bounds {
    pub(super) input_bytes: usize,
    pub(super) depth: usize,
    pub(super) nodes: usize,
}

static PROCESS: RwLock<Limits> = RwLock::new(Limits::NONE);
static REPOSITORY: RwLock<(Limits, Option<String>)> = RwLock::new((Limits::NONE, None));

thread_local! {
    static READING_REPO_FILE: RefCell<Option<String>> = const { RefCell::new(None) };
}

struct ReadingGuard(Option<String>);

impl Drop for ReadingGuard {
    fn drop(&mut self) {
        let previous = self.0.take();
        READING_REPO_FILE.with(|slot| {
            *slot.borrow_mut() = previous;
        });
    }
}

fn with_reading_repo_file<T>(path: &str, f: impl FnOnce() -> T) -> T {
    let previous = READING_REPO_FILE.with(|slot| slot.borrow_mut().replace(path.to_owned()));
    let _guard = ReadingGuard(previous);
    f()
}

/// The repository limits file path for diagnostics: the file currently being
/// read, else the file installed by [`use_repo_limits`], else [`REPO_FILE`].
pub(crate) fn active_repo_file() -> String {
    READING_REPO_FILE
        .with(|slot| slot.borrow().clone())
        .or_else(|| {
            REPOSITORY
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .1
                .clone()
        })
        .unwrap_or_else(|| REPO_FILE.to_owned())
}

/// Set the process-wide default, which a call's
/// [`Input::limits`](super::Input::limits) and a repository's
/// `.config/input.<ext>` override.
pub fn set_default_limits(limits: Limits) {
    *PROCESS.write().unwrap_or_else(PoisonError::into_inner) = limits;
}

/// Read `limits` from `root`'s `.config/input.<ext>` (default [`REPO_FILE`])
/// using [`Formats::builtin`] and install it for every later parse in this
/// process. A repository without the file overrides nothing. The file itself
/// is read under the process default, not under whatever repository was
/// installed before.
///
/// Returns each limit the repository raises above its default. Print each as
/// `{bin}: warning: {loosened}`. A raised limit is one above ctl-core's or
/// serde-saphyr's default, whatever the CLI set as its process default.
///
/// # Errors
///
/// An [`InputError`] when multiple `.config/input.*` files exist, when the
/// file cannot be read or parsed, or when it names a field [`Limits`] does not
/// have.
pub fn use_repo_limits(root: &Path) -> Result<Vec<Loosened>, InputError> {
    let formats = Formats::builtin();
    let found = ConfigLocator::new("input")
        .formats(formats.clone())
        .find(root)?;
    let (limits, active_file) = match found {
        Some(path) => {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .display()
                .to_string();
            let process = PROCESS
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let input = formats.open(&path)?;
            let repo: RepoFile = with_reading_repo_file(&relative, || {
                input.parse_within(&process, Raise::InProcess)
            })?;
            (repo.limits, Some(relative))
        }
        None => (Limits::NONE, None),
    };
    let loosened = active_file
        .as_deref()
        .map_or_else(Vec::new, |file| limits.loosened(file));
    *REPOSITORY.write().unwrap_or_else(PoisonError::into_inner) = (limits, active_file);
    Ok(loosened)
}

/// A limit a repository's limits file raises above its default.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Loosened {
    /// The repository limits file that raised it, relative to the repository
    /// root.
    pub file: String,
    /// The [`Limits`] field.
    pub field: &'static str,
    /// The repository's value.
    pub value: String,
    /// The default: ctl-core's for a field every format reads, and
    /// serde-saphyr's for a YAML-only field.
    pub default: String,
}

impl fmt::Display for Loosened {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} raises {} to {}, above the default {}",
            self.file, self.field, self.value, self.default
        )
    }
}

/// The shape of [`REPO_FILE`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepoFile {
    #[serde(default)]
    limits: Limits,
}

/// What a parse with `call` uses, field by field.
pub(super) fn effective(call: &Limits) -> Limits {
    let process = PROCESS.read().unwrap_or_else(PoisonError::into_inner);
    let call = call
        .clone()
        .or(&REPOSITORY.read().unwrap_or_else(PoisonError::into_inner).0);
    call.or(&process)
}

#[cfg(all(test, feature = "yaml"))]
mod tests {
    use serde_saphyr::Budget;

    use super::Limits;

    /// ctl-core states the three shared defaults, and a YAML text meets the
    /// same ones it met under serde-saphyr's. A serde-saphyr release that
    /// moves its defaults fails here before it ships.
    #[test]
    fn the_shared_defaults_match_serde_saphyr() {
        let budget = Budget::default();
        assert_eq!(
            budget.max_reader_input_bytes,
            Some(Limits::DEFAULT_MAX_READER_INPUT_BYTES)
        );
        assert_eq!(budget.max_depth, Limits::DEFAULT_MAX_DEPTH);
        assert_eq!(budget.max_nodes, Limits::DEFAULT_MAX_NODES);
    }
}
