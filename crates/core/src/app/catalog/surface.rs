//! Composable CLI surface crawler (`SurfaceCrawl`, `SurfaceCase`,
//! `SurfaceGroup`, `SurfaceToggle`) backing deterministic snapshot testing
//! across `--help`, `<cli> skill`, `<cli> describe`, `--usage-spec`, and shell
//! completions.

use std::collections::BTreeSet;

use bon::Builder;
use clap::{Command, CommandFactory, Parser};

use super::support;
use crate::app::App;
use crate::parser;

/// Built-in shell names crawled when [`SurfaceCrawl::completions`] is enabled.
const COMPLETION_SHELLS: [&str; 5] = ["bash", "zsh", "fish", "powershell", "elvish"];

/// Whether a CLI surface family is crawled or skipped by [`SurfaceCrawl`].
///
/// Closed set: each surface is either crawled or skipped.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum SurfaceToggle {
    /// Crawl this surface.
    #[default]
    Include,
    /// Skip this surface.
    Skip,
}

impl SurfaceToggle {
    /// Whether this surface is included.
    #[must_use]
    pub const fn is_included(self) -> bool {
        matches!(self, Self::Include)
    }
}

/// Logical surface family of a crawled [`SurfaceCase`].
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum SurfaceGroup {
    /// Root and subcommand `-h` / `--help` pages.
    Help,
    /// Built-in `<cli> skill` outputs (`--stub`, guide, `--frontmatter`,
    /// `--full`, `--topics`, and every declared `<topic>`).
    Skill,
    /// Built-in `<cli> describe --format json` outputs.
    Describe,
    /// Built-in `--usage-spec` output.
    UsageSpec,
    /// Built-in `<cli> completion <shell>` outputs.
    Completion,
    /// Extra caller-supplied invocations added via [`SurfaceCrawl::extra`].
    Custom,
}

/// One deterministic CLI invocation to execute and snapshot, produced by
/// [`App::surface_cases`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SurfaceCase {
    /// Clean, deterministic snapshot stem (for example `skill_stub`,
    /// `skill_guide`, `skill_topic_providers`, `help_root_long`,
    /// `describe_root`).
    pub name: String,
    /// Arguments passed after the binary name (for example
    /// `["skill", "--stub"]`).
    pub argv: Vec<String>,
    /// Surface group used to organize or filter snapshot suites.
    pub group: SurfaceGroup,
}

impl SurfaceCase {
    /// Create a custom surface case with `name` and `argv` (arguments after the
    /// binary name) in [`SurfaceGroup::Custom`].
    #[must_use]
    pub fn new(name: impl Into<String>, argv: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            name: name.into(),
            argv: argv.into_iter().map(Into::into).collect(),
            group: SurfaceGroup::Custom,
        }
    }

    /// Assign an explicit [`SurfaceGroup`] to this case.
    #[must_use]
    pub const fn group(mut self, group: SurfaceGroup) -> Self {
        self.group = group;
        self
    }

    fn builtin(name: impl Into<String>, argv: Vec<String>, group: SurfaceGroup) -> Self {
        Self {
            name: name.into(),
            argv,
            group,
        }
    }
}

/// Configurable declaration of which CLI surfaces [`App::surface_cases`]
/// crawls.
///
/// By default, [`SurfaceCrawl::default`] (and [`SurfaceCrawl::all`]) crawls
/// root `-h`/`--help`, every visible subcommand `--help`, every `<cli> skill`
/// tier and topic, and `<cli> describe --format json`. Every toggle, exclusion,
/// name prefix, and extra case can be customized through [`Self::builder`].
#[derive(Clone, Debug, Eq, PartialEq, Builder)]
#[builder(state_mod = surface_crawl_builder, derive(Debug))]
#[non_exhaustive]
pub struct SurfaceCrawl {
    /// Crawl root `-h` (`help_root_short`) and `--help` (`help_root_long`).
    /// Enabled by default.
    #[builder(default = SurfaceToggle::Include)]
    pub root_help: SurfaceToggle,
    /// Crawl every visible subcommand group and leaf `--help`
    /// (`help_<path>_long`). Enabled by default.
    #[builder(default = SurfaceToggle::Include)]
    pub subcommand_help: SurfaceToggle,
    /// Crawl every visible subcommand group and leaf `-h`
    /// (`help_<path>_short`). Skipped by default.
    #[builder(default = SurfaceToggle::Skip)]
    pub subcommand_short_help: SurfaceToggle,
    /// Crawl every built-in `<cli> skill` output when `skill` is enabled:
    /// `--stub`, live guide, `--frontmatter`, `--full`, `--topics`, and every
    /// declared topic `<slug>`. Enabled by default.
    #[builder(default = SurfaceToggle::Include)]
    pub skill: SurfaceToggle,
    /// Crawl root `<cli> describe --format json` when `describe` is enabled.
    /// Enabled by default.
    #[builder(default = SurfaceToggle::Include)]
    pub describe: SurfaceToggle,
    /// Crawl every visible leaf `<cli> describe <path...> --format json`.
    /// Skipped by default.
    #[builder(default = SurfaceToggle::Skip)]
    pub subcommand_describe: SurfaceToggle,
    /// Crawl `--usage-spec` when `App::mounted_as` is configured. Skipped by
    /// default.
    #[builder(default = SurfaceToggle::Skip)]
    pub usage_spec: SurfaceToggle,
    /// Crawl `<cli> completion <shell>` for all five shells when a `completion`
    /// subcommand exists. Skipped by default.
    #[builder(default = SurfaceToggle::Skip)]
    pub completions: SurfaceToggle,
    /// Space-joined subcommand paths (such as `"debug"` or `"queue add"`) to
    /// omit from subcommand help and subcommand describe crawling.
    #[builder(default, with = |items: impl IntoIterator<Item = impl Into<String>>| {
        items.into_iter().map(Into::into).collect()
    })]
    pub exclude_paths: Vec<String>,
    /// Exact snapshot case names to drop after crawling.
    #[builder(default, with = |items: impl IntoIterator<Item = impl Into<String>>| {
        items.into_iter().map(Into::into).collect()
    })]
    pub exclude_names: Vec<String>,
    /// Optional prefix prepended to every generated snapshot name
    /// (`<prefix>_<name>`).
    #[builder(into)]
    pub name_prefix: Option<String>,
    /// Additional custom [`SurfaceCase`] entries appended after crawled cases.
    #[builder(default, with = |items: impl IntoIterator<Item = SurfaceCase>| {
        items.into_iter().collect()
    })]
    pub extra: Vec<SurfaceCase>,
}

impl Default for SurfaceCrawl {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl SurfaceCrawl {
    /// Standard full surface crawl: root `-h`/`--help`, subcommand `--help`,
    /// every `<cli> skill` tier and topic, and `<cli> describe --format json`.
    #[must_use]
    pub fn all() -> Self {
        Self::default()
    }

    /// Empty crawl with every built-in surface skipped, ready to compose with
    /// custom toggles or `extra` cases.
    #[must_use]
    pub fn none() -> Self {
        Self::builder()
            .root_help(SurfaceToggle::Skip)
            .subcommand_help(SurfaceToggle::Skip)
            .skill(SurfaceToggle::Skip)
            .describe(SurfaceToggle::Skip)
            .build()
    }

    /// Crawl only `<cli> skill` outputs (`--stub`, guide, `--frontmatter`,
    /// `--full`, `--topics`, and every declared topic).
    #[must_use]
    pub fn skill_only() -> Self {
        Self {
            skill: SurfaceToggle::Include,
            ..Self::none()
        }
    }

    /// Crawl only root (`-h`/`--help`) and subcommand (`--help`) help pages.
    #[must_use]
    pub fn help_only() -> Self {
        Self {
            root_help: SurfaceToggle::Include,
            subcommand_help: SurfaceToggle::Include,
            ..Self::none()
        }
    }

    /// Crawl only `<cli> describe --format json`.
    #[must_use]
    pub fn describe_only() -> Self {
        Self {
            describe: SurfaceToggle::Include,
            ..Self::none()
        }
    }
}

impl<S: surface_crawl_builder::State> SurfaceCrawlBuilder<S> {
    /// Skip root `-h` and `--help`.
    pub fn without_root_help(self) -> SurfaceCrawlBuilder<surface_crawl_builder::SetRootHelp<S>>
    where
        S::RootHelp: surface_crawl_builder::IsUnset,
    {
        self.root_help(SurfaceToggle::Skip)
    }

    /// Skip subcommand `--help` crawling.
    pub fn without_subcommand_help(
        self,
    ) -> SurfaceCrawlBuilder<surface_crawl_builder::SetSubcommandHelp<S>>
    where
        S::SubcommandHelp: surface_crawl_builder::IsUnset,
    {
        self.subcommand_help(SurfaceToggle::Skip)
    }

    /// Also crawl `-h` for every visible subcommand.
    pub fn with_subcommand_short_help(
        self,
    ) -> SurfaceCrawlBuilder<surface_crawl_builder::SetSubcommandShortHelp<S>>
    where
        S::SubcommandShortHelp: surface_crawl_builder::IsUnset,
    {
        self.subcommand_short_help(SurfaceToggle::Include)
    }

    /// Skip built-in `<cli> skill` crawling.
    pub fn without_skill(self) -> SurfaceCrawlBuilder<surface_crawl_builder::SetSkill<S>>
    where
        S::Skill: surface_crawl_builder::IsUnset,
    {
        self.skill(SurfaceToggle::Skip)
    }

    /// Skip built-in `<cli> describe` crawling.
    pub fn without_describe(self) -> SurfaceCrawlBuilder<surface_crawl_builder::SetDescribe<S>>
    where
        S::Describe: surface_crawl_builder::IsUnset,
    {
        self.describe(SurfaceToggle::Skip)
    }

    /// Also crawl per-subcommand `<cli> describe <path...> --format json`.
    pub fn with_subcommand_describe(
        self,
    ) -> SurfaceCrawlBuilder<surface_crawl_builder::SetSubcommandDescribe<S>>
    where
        S::SubcommandDescribe: surface_crawl_builder::IsUnset,
    {
        self.subcommand_describe(SurfaceToggle::Include)
    }

    /// Also crawl `--usage-spec` when `App::mounted_as` is configured.
    pub fn with_usage_spec(self) -> SurfaceCrawlBuilder<surface_crawl_builder::SetUsageSpec<S>>
    where
        S::UsageSpec: surface_crawl_builder::IsUnset,
    {
        self.usage_spec(SurfaceToggle::Include)
    }

    /// Also crawl `<cli> completion <shell>` for all five shells.
    pub fn with_completions(self) -> SurfaceCrawlBuilder<surface_crawl_builder::SetCompletions<S>>
    where
        S::Completions: surface_crawl_builder::IsUnset,
    {
        self.completions(SurfaceToggle::Include)
    }
}

impl<C> App<C>
where
    C: Parser + CommandFactory,
{
    /// Enumerate deterministic CLI invocations matching `crawl` across
    /// `--help`, `<cli> skill` (all tiers and declared topics), `<cli>
    /// describe`, `--usage-spec`, and shell completions.
    #[must_use]
    pub fn surface_cases(&self, crawl: &SurfaceCrawl) -> Vec<SurfaceCase> {
        let mut visible = self.formats.augment(C::command());
        #[cfg(feature = "input-document")]
        {
            visible = self.with_input_flags(visible);
        }
        support::apply_cli_visibility(&mut visible, &self.command_meta);
        visible.build();

        let excluded_paths: BTreeSet<&str> =
            crawl.exclude_paths.iter().map(String::as_str).collect();
        let excluded_names: BTreeSet<&str> =
            crawl.exclude_names.iter().map(String::as_str).collect();

        let mut cases = Vec::new();
        collect_help_cases(&visible, crawl, &excluded_paths, &mut cases);
        self.collect_skill_cases(&visible, crawl, &mut cases);
        self.collect_describe_cases(&visible, crawl, &excluded_paths, &mut cases);
        self.collect_usage_cases(crawl, &mut cases);
        collect_completion_cases(&visible, crawl, &mut cases);
        cases.extend(crawl.extra.iter().cloned());

        cases.retain(|case| !excluded_names.contains(case.name.as_str()));
        if let Some(prefix) = crawl
            .name_prefix
            .as_deref()
            .map(str::trim)
            .filter(|prefix| !prefix.is_empty())
        {
            for case in &mut cases {
                case.name = format!("{prefix}_{}", case.name);
            }
        }
        cases
    }

    fn collect_skill_cases(
        &self,
        visible: &Command,
        crawl: &SurfaceCrawl,
        cases: &mut Vec<SurfaceCase>,
    ) {
        #[cfg(not(feature = "skill"))]
        let _ = (visible, crawl, cases);
        #[cfg(feature = "skill")]
        if crawl.skill.is_included()
            && self.skill_enabled.is_enabled()
            && visible.find_subcommand("skill").is_none()
        {
            cases.push(SurfaceCase::builtin(
                "skill_stub",
                vec!["skill".to_owned(), "--stub".to_owned()],
                SurfaceGroup::Skill,
            ));
            cases.push(SurfaceCase::builtin(
                "skill_guide",
                vec!["skill".to_owned()],
                SurfaceGroup::Skill,
            ));
            cases.push(SurfaceCase::builtin(
                "skill_frontmatter",
                vec!["skill".to_owned(), "--frontmatter".to_owned()],
                SurfaceGroup::Skill,
            ));
            cases.push(SurfaceCase::builtin(
                "skill_full",
                vec!["skill".to_owned(), "--full".to_owned()],
                SurfaceGroup::Skill,
            ));
            cases.push(SurfaceCase::builtin(
                "skill_topics",
                vec!["skill".to_owned(), "--topics".to_owned()],
                SurfaceGroup::Skill,
            ));
            for topic in self.skill_doc.topics() {
                let slug = topic.slug.as_str();
                cases.push(SurfaceCase::builtin(
                    format!("skill_topic_{}", sanitize_name(slug)),
                    vec!["skill".to_owned(), slug.to_owned()],
                    SurfaceGroup::Skill,
                ));
            }
        }
    }

    fn collect_describe_cases(
        &self,
        visible: &Command,
        crawl: &SurfaceCrawl,
        excluded_paths: &BTreeSet<&str>,
        cases: &mut Vec<SurfaceCase>,
    ) {
        #[cfg(not(feature = "describe"))]
        let _ = (visible, crawl, excluded_paths, cases);
        #[cfg(feature = "describe")]
        if self.describe_enabled.is_enabled() && visible.find_subcommand("describe").is_none() {
            if crawl.describe.is_included() {
                cases.push(SurfaceCase::builtin(
                    "describe_root",
                    vec![
                        "describe".to_owned(),
                        "--format".to_owned(),
                        "json".to_owned(),
                    ],
                    SurfaceGroup::Describe,
                ));
            }
            if crawl.subcommand_describe.is_included() {
                let catalog = self.catalog();
                for entry in &catalog.commands {
                    if !entry.expose.describe || entry.path.is_empty() {
                        continue;
                    }
                    let excluded = (1..=entry.path.len()).any(|len| {
                        entry.path.get(..len).is_some_and(|prefix| {
                            excluded_paths.contains(prefix.join(" ").as_str())
                        })
                    });
                    if excluded {
                        continue;
                    }
                    let mut argv = Vec::with_capacity(entry.path.len().saturating_add(3));
                    argv.push("describe".to_owned());
                    argv.extend(entry.path.iter().cloned());
                    argv.push("--format".to_owned());
                    argv.push("json".to_owned());
                    cases.push(SurfaceCase::builtin(
                        format!("describe_{}", sanitize_path(&entry.path)),
                        argv,
                        SurfaceGroup::Describe,
                    ));
                }
            }
        }
    }

    fn collect_usage_cases(&self, crawl: &SurfaceCrawl, cases: &mut Vec<SurfaceCase>) {
        #[cfg(not(feature = "usage"))]
        let _ = (crawl, cases);
        #[cfg(feature = "usage")]
        if crawl.usage_spec.is_included() && self.mounted_as.is_some() {
            cases.push(SurfaceCase::builtin(
                "usage_spec",
                vec!["--usage-spec".to_owned()],
                SurfaceGroup::UsageSpec,
            ));
        }
    }
}

fn collect_help_cases(
    visible: &Command,
    crawl: &SurfaceCrawl,
    excluded_paths: &BTreeSet<&str>,
    cases: &mut Vec<SurfaceCase>,
) {
    if crawl.root_help.is_included() {
        cases.push(SurfaceCase::builtin(
            "help_root_short",
            vec!["-h".to_owned()],
            SurfaceGroup::Help,
        ));
        cases.push(SurfaceCase::builtin(
            "help_root_long",
            vec!["--help".to_owned()],
            SurfaceGroup::Help,
        ));
    }
    if crawl.subcommand_help.is_included() || crawl.subcommand_short_help.is_included() {
        let mut path = Vec::new();
        walk_visible_help(visible, crawl, excluded_paths, &mut path, cases);
    }
}

fn walk_visible_help(
    level: &Command,
    crawl: &SurfaceCrawl,
    excluded_paths: &BTreeSet<&str>,
    path: &mut Vec<String>,
    cases: &mut Vec<SurfaceCase>,
) {
    for child in level.get_subcommands() {
        if child.is_hide_set() || parser::is_generated_help(child) {
            continue;
        }
        path.push(child.get_name().to_owned());
        let joined = path.join(" ");
        if !excluded_paths.contains(joined.as_str()) {
            let slug = sanitize_path(path);
            if crawl.subcommand_short_help.is_included() {
                let mut argv = path.clone();
                argv.push("-h".to_owned());
                cases.push(SurfaceCase::builtin(
                    format!("help_{slug}_short"),
                    argv,
                    SurfaceGroup::Help,
                ));
            }
            if crawl.subcommand_help.is_included() {
                let mut argv = path.clone();
                argv.push("--help".to_owned());
                cases.push(SurfaceCase::builtin(
                    format!("help_{slug}_long"),
                    argv,
                    SurfaceGroup::Help,
                ));
            }
            walk_visible_help(child, crawl, excluded_paths, path, cases);
        }
        path.pop();
    }
}

fn collect_completion_cases(visible: &Command, crawl: &SurfaceCrawl, cases: &mut Vec<SurfaceCase>) {
    if crawl.completions.is_included()
        && visible
            .find_subcommand("completion")
            .is_some_and(|cmd| !cmd.is_hide_set())
    {
        for shell in COMPLETION_SHELLS {
            cases.push(SurfaceCase::builtin(
                format!("completion_{shell}"),
                vec!["completion".to_owned(), shell.to_owned()],
                SurfaceGroup::Completion,
            ));
        }
    }
}

fn sanitize_path(path: &[String]) -> String {
    path.iter()
        .map(|segment| sanitize_name(segment))
        .collect::<Vec<_>>()
        .join("__")
}

fn sanitize_name(raw: &str) -> String {
    raw.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::sanitize_path;

    #[test]
    fn sanitize_path_distinguishes_segments_hyphens_and_underscores() {
        let nested = sanitize_path(&["foo".to_owned(), "bar".to_owned()]);
        let hyphen = sanitize_path(&["foo-bar".to_owned()]);
        let underscore = sanitize_path(&["foo_bar".to_owned()]);
        assert_eq!(nested, "foo__bar");
        assert_eq!(hyphen, "foo-bar");
        assert_eq!(underscore, "foo_bar");
    }
}
