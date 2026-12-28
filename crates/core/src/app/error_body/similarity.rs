//! Zero-dependency typo and similarity matching for parse errors and built-in
//! verbs (`describe`, `man`, `skill`).
//!
//! Ranks candidates by case-insensitive exact match, prefix match, substring
//! match, and Damerau-Levenshtein (optimal string alignment) distance without
//! pulling `strsim` or enabling Clap's `suggestions` feature.

use clap::{ArgMatches, Command, error::ErrorKind};
use indoc::{formatdoc, indoc};

use crate::model::{ErrorBody, ParseFailure};

const MAX_SUGGESTIONS: usize = 3;

/// Match tier ordered from strongest to weakest before edit distance.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum MatchTier {
    Exact,
    Prefix,
    Substring,
    EditDistance,
}

/// Rank up to `limit` candidates similar to `query`.
#[must_use]
pub(crate) fn rank_candidates(query: &str, candidates: &[&str], limit: usize) -> Vec<String> {
    let pairs: Vec<(&str, &str)> = candidates
        .iter()
        .copied()
        .map(|candidate| (candidate, candidate))
        .collect();
    rank_labeled_candidates(query, &pairs, limit)
}

/// Rank up to `limit` long flags (`--name`) similar to `query`, stripping
/// leading dashes before comparing so typos match the flag name directly.
#[must_use]
pub(crate) fn rank_flag_candidates(query: &str, candidates: &[&str], limit: usize) -> Vec<String> {
    let stripped_query = query.trim_start_matches('-');
    if stripped_query.len() < 2 {
        return Vec::new();
    }
    let pairs: Vec<(&str, &str)> = candidates
        .iter()
        .copied()
        .map(|candidate| (candidate.trim_start_matches('-'), candidate))
        .collect();
    rank_labeled_candidates(stripped_query, &pairs, limit)
}

/// Rank up to `limit` canonical labels by scoring each `(term, canonical)`
/// pair against `query` and deduplicating by `canonical`.
#[must_use]
pub(crate) fn rank_labeled_candidates(
    query: &str,
    candidates: &[(&str, &str)],
    limit: usize,
) -> Vec<String> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut scored: Vec<(MatchTier, usize, usize, &str)> = candidates
        .iter()
        .filter_map(|&(term, canonical)| {
            let score = score_term(&needle, term)?;
            Some((score.0, score.1, canonical.len(), canonical))
        })
        .collect();
    scored.sort();

    let mut out: Vec<String> = Vec::new();
    for (_, _, _, canonical) in scored {
        if !out.iter().any(|existing| existing == canonical) {
            out.push(canonical.to_owned());
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

/// Format ranked suggestions for inline human prose: `'a'`, `'a' or 'b'`, or
/// `'a', 'b', or 'c'`.
#[must_use]
pub(crate) fn format_did_you_mean(suggestions: &[String]) -> String {
    match suggestions {
        [] => String::new(),
        [only] => format!("'{only}'"),
        [first, second] => format!("'{first}' or '{second}'"),
        [head @ .., last] => {
            let quoted: Vec<String> = head.iter().map(|entry| format!("'{entry}'")).collect();
            format!("{}, or '{last}'", quoted.join(", "))
        }
    }
}

/// Format ranked suggestions with backticks for built-in verb error messages.
#[cfg(any(test, feature = "describe", feature = "skill", feature = "man"))]
#[must_use]
pub(crate) fn format_backtick_suggestions(suggestions: &[String]) -> String {
    match suggestions {
        [] => String::new(),
        [only] => format!("`{only}`"),
        [first, second] => format!("`{first}` or `{second}`"),
        [head @ .., last] => {
            let quoted: Vec<String> = head.iter().map(|entry| format!("`{entry}`")).collect();
            format!("{}, or `{last}`", quoted.join(", "))
        }
    }
}

/// Attach zero-dependency similarity suggestions to `body` for unknown
/// subcommands (including active built-in verbs), unknown long flags, and
/// invalid enumerated values.
///
/// Leaves `body` untouched when Clap already produced suggestions (for example
/// when a consumer enabled `clap/suggestions`) or when no candidate meets the
/// similarity threshold.
pub(crate) fn attach_similarity(
    error: &clap::Error,
    command: &Command,
    selected: Option<&ArgMatches>,
    args: &[String],
    active_builtins: &[&str],
    mut body: ErrorBody,
) -> ErrorBody {
    let mut built = command.clone();
    built.build();
    let (depth, active_cmd) = resolve_active_command(&built, selected);

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only unrecognized subcommands, arguments, and enumerated values carry typo candidates"
    )]
    match error.kind() {
        ErrorKind::InvalidSubcommand => {
            attach_subcommand_suggestions(active_cmd, depth, args, active_builtins, &mut body);
        }
        ErrorKind::UnknownArgument => {
            attach_argument_suggestions(active_cmd, args, &mut body);
        }
        ErrorKind::InvalidValue => {
            attach_value_suggestions(active_cmd, args, &mut body);
        }
        _ => {}
    }
    body
}

fn attach_subcommand_suggestions(
    active_cmd: &Command,
    depth: usize,
    args: &[String],
    active_builtins: &[&str],
    body: &mut ErrorBody,
) {
    let already_suggested = body
        .parse
        .as_ref()
        .is_some_and(|parse| !parse.suggested_subcommands.is_empty());
    let Some(query) = (!already_suggested)
        .then(|| {
            body.parse
                .as_ref()
                .and_then(|parse| parse.subcommand.clone())
                .or_else(|| find_unknown_subcommand_token(active_cmd, depth, args))
        })
        .flatten()
    else {
        return;
    };

    let mut pairs: Vec<(&str, &str)> = Vec::new();
    for sub in active_cmd
        .get_subcommands()
        .filter(|sub| !sub.is_hide_set())
    {
        let canonical = sub.get_name();
        pairs.push((canonical, canonical));
        for alias in sub.get_visible_aliases() {
            pairs.push((alias, canonical));
        }
    }
    if depth == 0 {
        for builtin in active_builtins {
            pairs.push((builtin, builtin));
        }
    }

    let suggestions = rank_labeled_candidates(&query, &pairs, MAX_SUGGESTIONS);
    if !suggestions.is_empty() {
        apply_pretty_tip(body, &suggestions);
        let parse = body
            .parse
            .take()
            .unwrap_or_else(|| ParseFailure::new("invalid_subcommand"))
            .suggested_subcommands(suggestions);
        *body = body.clone().parse(parse);
    }
}

fn attach_argument_suggestions(active_cmd: &Command, args: &[String], body: &mut ErrorBody) {
    let already_suggested = body
        .parse
        .as_ref()
        .is_some_and(|parse| !parse.suggested_arguments.is_empty());
    let Some(query) = (!already_suggested)
        .then(|| {
            body.parse
                .as_ref()
                .and_then(|parse| parse.argument.clone())
                .or_else(|| find_unknown_long_flag(active_cmd, args))
        })
        .flatten()
        .filter(|query| query.starts_with("--"))
    else {
        return;
    };
    let token = query.split('=').next().unwrap_or(&query);

    let mut candidates: Vec<String> = Vec::new();
    for arg in active_cmd.get_arguments().filter(|arg| !arg.is_hide_set()) {
        if let Some(long) = arg.get_long() {
            candidates.push(format!("--{long}"));
        }
        if let Some(aliases) = arg.get_visible_aliases() {
            for alias in aliases {
                candidates.push(format!("--{alias}"));
            }
        }
    }
    let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
    let suggestions = rank_flag_candidates(token, &refs, MAX_SUGGESTIONS);
    if !suggestions.is_empty() {
        apply_pretty_tip(body, &suggestions);
        let parse = body
            .parse
            .take()
            .unwrap_or_else(|| ParseFailure::new("unknown_argument"))
            .suggested_arguments(suggestions);
        *body = body.clone().parse(parse);
    }
}

fn attach_value_suggestions(active_cmd: &Command, args: &[String], body: &mut ErrorBody) {
    let already_suggested = body
        .parse
        .as_ref()
        .is_some_and(|parse| !parse.suggested_inputs.is_empty());
    let Some((query, choices)) = (!already_suggested)
        .then(|| {
            let (query, choices) = extract_rejected_choice(active_cmd, args, body.parse.as_ref());
            query.map(|query| (query, choices))
        })
        .flatten()
    else {
        return;
    };
    let refs: Vec<&str> = choices.iter().map(String::as_str).collect();
    let suggestions = rank_candidates(&query, &refs, MAX_SUGGESTIONS);
    if !suggestions.is_empty() {
        apply_pretty_tip(body, &suggestions);
        let parse = body
            .parse
            .take()
            .unwrap_or_else(|| ParseFailure::new("invalid_value"))
            .suggested_inputs(suggestions);
        *body = body.clone().parse(parse);
    }
}

fn apply_pretty_tip(body: &mut ErrorBody, suggestions: &[String]) {
    let base = body.text().unwrap_or(body.message.as_str()).to_owned();
    if base.contains("a similar ") || base.contains("did you mean ") {
        return;
    }
    let tip = format!("  tip: did you mean {}?", format_did_you_mean(suggestions));
    let marker = indoc! {"

        Usage:"};
    let updated = base.split_once(marker).map_or_else(
        || {
            formatdoc! {
                "{head}

                {tip}",
                head = base.trim_end(),
            }
        },
        |(head, tail)| {
            formatdoc! {
                "{head}

                {tip}

                Usage:{tail}",
                head = head.trim_end(),
            }
        },
    );
    *body = body.clone().with_text(updated);
}

fn resolve_active_command<'a>(
    mut cmd: &'a Command,
    mut matches: Option<&'a ArgMatches>,
) -> (usize, &'a Command) {
    let mut depth = 0usize;
    while let Some((name, below)) = matches.and_then(ArgMatches::subcommand) {
        let Some(sub) = cmd.find_subcommand(name) else {
            break;
        };
        cmd = sub;
        matches = Some(below);
        depth += 1;
    }
    (depth, cmd)
}

fn find_unknown_subcommand_token(
    active_cmd: &Command,
    depth: usize,
    args: &[String],
) -> Option<String> {
    let mut seen_subcommands = 0usize;
    let mut skip_next = false;
    for token in args.iter().skip(1) {
        if token == "--" {
            break;
        }
        if skip_next {
            skip_next = false;
            continue;
        }
        if token.starts_with('-') {
            if flag_takes_next_token(active_cmd, token) {
                skip_next = true;
            }
            continue;
        }
        if seen_subcommands < depth {
            seen_subcommands += 1;
            continue;
        }
        return Some(token.clone());
    }
    None
}

fn find_unknown_long_flag(active_cmd: &Command, args: &[String]) -> Option<String> {
    for token in args.iter().skip(1) {
        if token == "--" {
            break;
        }
        if let Some(rest) = token.strip_prefix("--") {
            let name = rest.split('=').next().unwrap_or(rest);
            if !name.is_empty() && !command_knows_long(active_cmd, name) {
                return Some(format!("--{name}"));
            }
        }
    }
    None
}

fn command_knows_long(cmd: &Command, name: &str) -> bool {
    cmd.get_arguments().any(|arg| {
        arg.get_long() == Some(name)
            || arg
                .get_all_aliases()
                .is_some_and(|aliases| aliases.contains(&name))
    })
}

fn extract_rejected_choice(
    active_cmd: &Command,
    args: &[String],
    parse: Option<&ParseFailure>,
) -> (Option<String>, Vec<String>) {
    if let Some(failure) = parse
        && let Some(rejected) = &failure.rejected
        && !failure.allowed.is_empty()
    {
        return (Some(rejected.clone()), failure.allowed.clone());
    }
    let mut iter = args.iter().skip(1);
    while let Some(token) = iter.next() {
        if token == "--" {
            break;
        }
        let (flag_name, inline_val) = if let Some(rest) = token.strip_prefix("--") {
            rest.split_once('=')
                .map_or((rest, None), |(name, val)| (name, Some(val)))
        } else {
            continue;
        };
        let Some(arg) = active_cmd
            .get_arguments()
            .find(|arg| arg.get_long() == Some(flag_name))
        else {
            continue;
        };
        let choices: Vec<String> = arg
            .get_possible_values()
            .into_iter()
            .filter(|possible| !possible.is_hide_set())
            .map(|possible| possible.get_name().to_owned())
            .collect();
        if choices.is_empty() {
            continue;
        }
        let supplied = inline_val.or_else(|| iter.next().map(String::as_str));
        if let Some(supplied) = supplied
            && !choices
                .iter()
                .any(|choice| choice.eq_ignore_ascii_case(supplied))
        {
            return (Some(supplied.to_owned()), choices);
        }
    }
    (None, Vec::new())
}

fn flag_takes_next_token(cmd: &Command, token: &str) -> bool {
    token.strip_prefix("--").map_or_else(
        || {
            token
                .strip_prefix('-')
                .and_then(|rest| {
                    let mut chars = rest.chars();
                    let short = chars.next()?;
                    chars.next().is_none().then_some(short)
                })
                .and_then(|short| {
                    cmd.get_arguments()
                        .find(|arg| arg.get_short() == Some(short))
                })
                .is_some_and(|arg| arg.get_action().takes_values())
        },
        |rest| {
            !rest.contains('=')
                && cmd
                    .get_arguments()
                    .find(|arg| arg.get_long() == Some(rest))
                    .is_some_and(|arg| arg.get_action().takes_values())
        },
    )
}

fn score_term(needle: &str, candidate: &str) -> Option<(MatchTier, usize)> {
    let hay = candidate.trim().to_ascii_lowercase();
    let needle_len = needle.chars().count();
    let hay_len = hay.chars().count();
    match hay.as_str() {
        "" => None,
        hay if needle == hay => Some((MatchTier::Exact, 0)),
        hay if needle_len >= 2
            && (hay.starts_with(needle) || (hay_len >= 2 && needle.starts_with(hay))) =>
        {
            Some((MatchTier::Prefix, hay_len.abs_diff(needle_len)))
        }
        hay if needle_len >= 3 && hay.contains(needle) => {
            Some((MatchTier::Substring, hay_len.saturating_sub(needle_len)))
        }
        hay => {
            let distance = damerau_levenshtein(needle, hay);
            let max_distance = match needle_len {
                0..=1 => 0,
                2..=3 => 1,
                4..=7 => 2,
                _ => 3,
            };
            let longest = needle_len.max(hay_len);
            (distance > 0 && distance <= max_distance && distance * 2 <= longest)
                .then_some((MatchTier::EditDistance, distance))
        }
    }
}

/// Optimal string alignment distance (Damerau-Levenshtein with adjacent
/// transpositions).
pub(crate) fn damerau_levenshtein(left: &str, right: &str) -> usize {
    let a: Vec<char> = left.chars().collect();
    let b: Vec<char> = right.chars().collect();
    let rows = a.len();
    let cols = b.len();
    if rows == 0 {
        return cols;
    }
    if cols == 0 {
        return rows;
    }

    let stride = cols + 1;
    let mut prev_prev = vec![0usize; stride];
    let mut prev: Vec<usize> = (0..=cols).collect();
    let mut curr = vec![0usize; stride];

    for (row_idx, &a_ch) in a.iter().enumerate() {
        let row = row_idx + 1;
        if let Some(first) = curr.first_mut() {
            *first = row;
        }
        let prev_a = row_idx.checked_sub(1).and_then(|idx| a.get(idx)).copied();
        for (col_idx, &b_ch) in b.iter().enumerate() {
            let col = col_idx + 1;
            let cost = usize::from(a_ch != b_ch);
            let deletion = prev.get(col).copied().unwrap_or(usize::MAX - 1) + 1;
            let insertion = curr.get(col_idx).copied().unwrap_or(usize::MAX - 1) + 1;
            let substitution = prev.get(col_idx).copied().unwrap_or(usize::MAX - 1) + cost;
            let mut best = deletion.min(insertion).min(substitution);
            if let (Some(prev_a_ch), Some(prev_col)) = (prev_a, col_idx.checked_sub(1))
                && b.get(prev_col).copied() == Some(a_ch)
                && prev_a_ch == b_ch
            {
                let transposition = prev_prev.get(prev_col).copied().unwrap_or(usize::MAX - 1) + 1;
                best = best.min(transposition);
            }
            if let Some(slot) = curr.get_mut(col) {
                *slot = best;
            }
        }
        let recycled = prev_prev;
        prev_prev = prev;
        prev = curr;
        curr = recycled;
    }
    prev.last().copied().unwrap_or(0)
}

#[cfg(test)]
mod tests;
