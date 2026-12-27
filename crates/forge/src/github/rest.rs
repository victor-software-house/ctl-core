//! High-level feature-gated GitHub REST helpers layered over the generated
//! `2026-03-10` client.

#[cfg(feature = "github-git")]
use std::fmt::Write as _;

#[cfg(feature = "github-pulls")]
use bok::Builder;
#[cfg(feature = "github-git")]
use generated::client::{
    Error as RestError, GitCreateRefParams, GitGetCommitError, GitGetCommitParams,
};
#[cfg(feature = "github-pulls")]
use generated::client::{PullsCreateParams, PullsGetParams, PullsListParams, PullsUpdateParams};
#[cfg(feature = "github-repos")]
use generated::client::{ReposGetParams, ReposUpdateParams};
#[cfg(feature = "github-repos")]
use generated::types::ReposUpdateBody;
#[cfg(feature = "github-git")]
use generated::types::read::GitRef;
#[cfg(feature = "github-pulls")]
use generated::types::read::PullRequest;
#[cfg(feature = "github-git")]
use generated::types::{GitUpdateRefBody, PullRequestStackBase};
#[cfg(feature = "github-pulls")]
use generated::types::{IssuesListState, PullsCreateBody, PullsUpdateBody};

#[cfg(any(
    feature = "github-git",
    feature = "github-repos",
    feature = "github-pulls"
))]
use super::{GitHubClient, GitHubError, generated};

/// Whether [`GitHubClient::update_ref`] requires a fast-forward update or
/// forces the reference to point at the new commit SHA.
#[cfg(feature = "github-git")]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RefUpdateMode {
    /// Reject non-fast-forward updates (`force: false`).
    #[default]
    FastForward,
    /// Allow non-fast-forward updates (`force: true`).
    Force,
}

#[cfg(feature = "github-git")]
impl GitHubClient {
    /// Checks whether commit `sha` exists in `owner/repo` via
    /// `GET /repos/{owner}/{repo}/git/commits/{commit_sha}`.
    ///
    /// Returns `Ok(false)` on HTTP 404 or 409 (empty repository).
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] on non-404/409 HTTP or transport failures.
    pub async fn commit_exists(
        &self,
        owner: &str,
        repo: &str,
        sha: &str,
    ) -> Result<bool, GitHubError> {
        let params = GitGetCommitParams {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            commit_sha: sha.to_owned(),
        };
        match self.rest.git_get_commit(params).send().await {
            Ok(_) => Ok(true),
            Err(RestError::Declared(resp))
                if matches!(
                    resp.value(),
                    GitGetCommitError::NotFound(_) | GitGetCommitError::Conflict(_)
                ) =>
            {
                Ok(false)
            }
            Err(err) => Err(self.map_rest_error("git_get_commit", err).await),
        }
    }

    /// Creates a Git reference (`refs/heads/...`) at `sha` via
    /// `POST /repos/{owner}/{repo}/git/refs`, returning the created ref name.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] when GitHub rejects the ref creation or
    /// transport fails.
    pub async fn create_ref(
        &self,
        owner: &str,
        repo: &str,
        ref_name: &str,
        sha: &str,
    ) -> Result<String, GitHubError> {
        let params = GitCreateRefParams {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            body: PullRequestStackBase {
                ref_: ref_name.to_owned(),
                sha: sha.to_owned(),
            },
        };
        match self.rest.git_create_ref(params).send().await {
            Ok(ok) => Ok(ok
                .into_value()
                .body
                .ref_
                .unwrap_or_else(|| ref_name.to_owned())),
            Err(err) => Err(self.map_rest_error("git_create_ref", err).await),
        }
    }

    /// Reads a Git reference (`tags/<tag>` or `heads/<branch>`) via
    /// `GET /repos/{owner}/{repo}/git/ref/{ref_path}`, preserving `/`
    /// separators between encoded path segments.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] when any path segment is empty or a dot
    /// traversal segment (`.` or `..`), or on API, decode, or transport
    /// failure.
    pub async fn get_ref(
        &self,
        owner: &str,
        repo: &str,
        ref_path: &str,
    ) -> Result<GitRef, GitHubError> {
        let url = self.git_ref_url("git_get_ref", "ref", owner, repo, ref_path)?;
        let response =
            self.http
                .get(&url)
                .send()
                .await
                .map_err(|source| GitHubError::Transport {
                    operation: "git_get_ref",
                    source: source.without_url(),
                })?;
        let bytes = self.read_response_bytes("git_get_ref", response).await?;
        serde_json::from_slice(&bytes).map_err(|err| GitHubError::Decode {
            operation: "git_get_ref",
            message: self.redact_str(&err.to_string()),
        })
    }

    /// Updates an existing Git reference (`heads/<branch>` or `tags/<tag>`) to
    /// `sha` via `PATCH /repos/{owner}/{repo}/git/refs/{ref_path}`, preserving
    /// `/` separators between encoded path segments.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] when any path segment is empty or a dot
    /// traversal segment (`.` or `..`), or on API or transport failure.
    pub async fn update_ref(
        &self,
        owner: &str,
        repo: &str,
        ref_path: &str,
        sha: &str,
        mode: RefUpdateMode,
    ) -> Result<(), GitHubError> {
        let url = self.git_ref_url("git_update_ref", "refs", owner, repo, ref_path)?;
        let body = GitUpdateRefBody {
            sha: sha.to_owned(),
            force: Some(matches!(mode, RefUpdateMode::Force)),
        };
        let response = self
            .http
            .patch(&url)
            .json(&body)
            .send()
            .await
            .map_err(|source| GitHubError::Transport {
                operation: "git_update_ref",
                source: source.without_url(),
            })?;
        let _ = self.read_response_bytes("git_update_ref", response).await?;
        Ok(())
    }

    /// Deletes a Git reference (`heads/<branch>` or `tags/<tag>`) via
    /// `DELETE /repos/{owner}/{repo}/git/refs/{ref_path}`, preserving `/`
    /// separators between encoded path segments.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] when any path segment is empty or a dot
    /// traversal segment (`.` or `..`), or on API or transport failure.
    pub async fn delete_ref(
        &self,
        owner: &str,
        repo: &str,
        ref_path: &str,
    ) -> Result<(), GitHubError> {
        let url = self.git_ref_url("git_delete_ref", "refs", owner, repo, ref_path)?;
        let response =
            self.http
                .delete(&url)
                .send()
                .await
                .map_err(|source| GitHubError::Transport {
                    operation: "git_delete_ref",
                    source: source.without_url(),
                })?;
        let _ = self.read_response_bytes("git_delete_ref", response).await?;
        Ok(())
    }

    fn git_ref_url(
        &self,
        operation: &'static str,
        resource: &str,
        owner: &str,
        repo: &str,
        ref_path: &str,
    ) -> Result<String, GitHubError> {
        let base = &self.api_base_url;
        let owner = encode_single_segment(operation, "owner", owner)?;
        let repo = encode_single_segment(operation, "repo", repo)?;
        let encoded_ref = encode_ref_path(operation, ref_path)?;
        Ok(format!(
            "{base}/repos/{owner}/{repo}/git/{resource}/{encoded_ref}"
        ))
    }
}

#[cfg(feature = "github-git")]
fn is_unsafe_path_segment(segment: &str) -> bool {
    segment.is_empty()
        || segment == "."
        || segment == ".."
        || segment.contains('/')
        || segment.contains('\\')
}

#[cfg(feature = "github-git")]
fn encode_single_segment(
    operation: &'static str,
    field: &str,
    segment: &str,
) -> Result<String, GitHubError> {
    if is_unsafe_path_segment(segment) {
        return Err(GitHubError::Decode {
            operation,
            message: format!("invalid URL path segment for `{field}`"),
        });
    }
    Ok(percent_encode_segment(segment))
}

#[cfg(feature = "github-git")]
fn percent_encode_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

#[cfg(feature = "github-git")]
fn encode_ref_path(operation: &'static str, ref_path: &str) -> Result<String, GitHubError> {
    let segments: Vec<&str> = ref_path.split('/').collect();
    if segments
        .iter()
        .any(|segment| is_unsafe_path_segment(segment))
    {
        return Err(GitHubError::Decode {
            operation,
            message: "invalid URL path segment in `ref_path`".to_owned(),
        });
    }
    Ok(segments
        .into_iter()
        .map(percent_encode_segment)
        .collect::<Vec<_>>()
        .join("/"))
}

#[cfg(feature = "github-repos")]
impl GitHubClient {
    /// Reads the repository's configured default branch via
    /// `GET /repos/{owner}/{repo}`.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] on API or transport failure.
    pub async fn get_default_branch(
        &self,
        owner: &str,
        repo: &str,
    ) -> Result<Option<String>, GitHubError> {
        let params = ReposGetParams {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
        };
        match self.rest.repos_get(params).send().await {
            Ok(resp) => Ok(resp.into_value().default_branch),
            Err(err) => Err(self.map_rest_error("repos_get", err).await),
        }
    }

    /// Updates the repository's default branch via `PATCH
    /// /repos/{owner}/{repo}`.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] when GitHub rejects the update or transport
    /// fails.
    pub async fn set_default_branch(
        &self,
        owner: &str,
        repo: &str,
        default_branch: &str,
    ) -> Result<(), GitHubError> {
        let body = ReposUpdateBody {
            default_branch: Some(default_branch.to_owned()),
            ..Default::default()
        };
        let params = ReposUpdateParams {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            body: Some(body),
        };
        match self.rest.repos_update(params).send().await {
            Ok(_) => Ok(()),
            Err(err) => Err(self.map_rest_error("repos_update", err).await),
        }
    }
}

/// Compact summary of a GitHub pull request returned by high-level helpers.
#[cfg(feature = "github-pulls")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestSummary {
    /// Pull request number.
    pub number: u64,
    /// Web URL (`html_url`).
    pub html_url: String,
    /// Head branch name (`head.ref`).
    pub head_ref: String,
    /// Head commit SHA (`head.sha`).
    pub head_sha: String,
    /// Base branch name (`base.ref`).
    pub base_ref: String,
}

/// Head branch metadata for a single pull request.
#[cfg(feature = "github-pulls")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestHead {
    /// Pull request number.
    pub number: u64,
    /// Web URL (`html_url`).
    pub html_url: String,
    /// Head branch name (`head.ref`).
    pub head_ref: String,
    /// Head commit SHA (`head.sha`).
    pub head_sha: String,
    /// Head repository `owner/name` slug when present.
    pub head_repo_full_name: Option<String>,
}

/// Whether a newly opened pull request starts ready for review or as a draft.
#[cfg(feature = "github-pulls")]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestDraft {
    /// Open the pull request ready for review.
    #[default]
    Ready,
    /// Open the pull request as a draft.
    Draft,
}

/// Input parameters for [`GitHubClient::create_pr`].
#[cfg(feature = "github-pulls")]
#[derive(Debug, Clone, Copy, Builder)]
#[bok(const)]
pub struct CreatePullRequest<'a> {
    /// Repository owner.
    pub owner: &'a str,
    /// Repository name.
    pub repo: &'a str,
    /// Pull request title.
    pub title: &'a str,
    /// Head branch name.
    pub head: &'a str,
    /// Base branch name.
    pub base: &'a str,
    /// Optional pull request body markdown.
    pub body: Option<&'a str>,
    /// Whether to open as a draft pull request.
    #[bok(default = PullRequestDraft::Ready)]
    pub draft: PullRequestDraft,
}

/// Input parameters for [`GitHubClient::update_pr`].
#[cfg(feature = "github-pulls")]
#[derive(Debug, Clone, Copy, Builder)]
#[bok(const)]
pub struct UpdatePullRequest<'a> {
    /// Repository owner.
    pub owner: &'a str,
    /// Repository name.
    pub repo: &'a str,
    /// Pull request number.
    pub number: u64,
    /// Optional updated title.
    pub title: Option<&'a str>,
    /// Optional updated body markdown.
    pub body: Option<&'a str>,
    /// Optional updated base branch.
    pub base: Option<&'a str>,
}

#[cfg(feature = "github-pulls")]
impl GitHubClient {
    /// Finds an open pull request in `owner/repo` whose head branch equals
    /// `head_branch` and whose head repository is the target repository itself
    /// (filtering out cross-repository fork PRs).
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] on API or transport failure.
    pub async fn find_open_pr(
        &self,
        owner: &str,
        repo: &str,
        head_branch: &str,
        base_branch: Option<&str>,
    ) -> Result<Option<PullRequestSummary>, GitHubError> {
        let target_full_name = format!("{owner}/{repo}");
        let params = PullsListParams {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            state: Some(IssuesListState::Open),
            head: Some(format!("{owner}:{head_branch}")),
            base: base_branch.map(ToOwned::to_owned),
            sort: None,
            direction: None,
            per_page: Some(100),
            page: Some(1),
        };
        let list = match self.rest.pulls_list(params).send().await {
            Ok(resp) => resp.into_value().body,
            Err(err) => return Err(self.map_rest_error("pulls_list", err).await),
        };

        for pr in list {
            let Some(head) = pr.head.as_ref() else {
                continue;
            };
            let head_repo_matches = head
                .repo
                .as_ref()
                .and_then(|r| r.full_name.as_deref())
                .is_some_and(|full_name| full_name.eq_ignore_ascii_case(&target_full_name));
            if !head_repo_matches {
                continue;
            }
            if head.ref_.as_deref() != Some(head_branch) {
                continue;
            }
            let Some(number) = pr.number.and_then(|n| u64::try_from(n).ok()) else {
                continue;
            };
            return Ok(Some(PullRequestSummary {
                number,
                html_url: pr.html_url.unwrap_or_default(),
                head_ref: head.ref_.clone().unwrap_or_default(),
                head_sha: head.sha.clone().unwrap_or_default(),
                base_ref: pr.base.and_then(|b| b.ref_).unwrap_or_default(),
            }));
        }

        Ok(None)
    }

    /// Creates a pull request via `POST /repos/{owner}/{repo}/pulls`.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] on API or transport failure.
    pub async fn create_pr(
        &self,
        request: &CreatePullRequest<'_>,
    ) -> Result<PullRequestSummary, GitHubError> {
        let params = PullsCreateParams {
            owner: request.owner.to_owned(),
            repo: request.repo.to_owned(),
            body: PullsCreateBody {
                title: Some(request.title.to_owned()),
                head: request.head.to_owned(),
                base: request.base.to_owned(),
                body: request.body.map(ToOwned::to_owned),
                draft: Some(matches!(request.draft, PullRequestDraft::Draft)),
                head_repo: None,
                issue: None,
                maintainer_can_modify: None,
            },
        };
        let created = match self.rest.pulls_create(params).send().await {
            Ok(resp) => resp.into_value().body,
            Err(err) => return Err(self.map_rest_error("pulls_create", err).await),
        };
        pr_summary_from_full("pulls_create", created)
    }

    /// Updates a pull request via `PATCH
    /// /repos/{owner}/{repo}/pulls/{pull_number}`.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] on API or transport failure.
    pub async fn update_pr(
        &self,
        request: &UpdatePullRequest<'_>,
    ) -> Result<PullRequestSummary, GitHubError> {
        let pull_number = i64::try_from(request.number).map_err(|err| GitHubError::Decode {
            operation: "pulls_update",
            message: format!(
                "pull request number {} exceeds i64::MAX: {err}",
                request.number
            ),
        })?;
        let params = PullsUpdateParams {
            owner: request.owner.to_owned(),
            repo: request.repo.to_owned(),
            pull_number,
            body: Some(PullsUpdateBody {
                title: request.title.map(ToOwned::to_owned),
                body: request.body.map(ToOwned::to_owned),
                base: request.base.map(ToOwned::to_owned),
                state: None,
                maintainer_can_modify: None,
            }),
        };
        let updated = match self.rest.pulls_update(params).send().await {
            Ok(resp) => resp.into_value(),
            Err(err) => return Err(self.map_rest_error("pulls_update", err).await),
        };
        pr_summary_from_full("pulls_update", updated)
    }

    /// Fetches head ref metadata for a pull request via
    /// `GET /repos/{owner}/{repo}/pulls/{pull_number}`.
    ///
    /// # Errors
    ///
    /// Returns [`GitHubError`] on API or transport failure.
    pub async fn get_pr_head(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<PullRequestHead, GitHubError> {
        let pull_number = i64::try_from(number).map_err(|err| GitHubError::Decode {
            operation: "pulls_get",
            message: format!("pull request number {number} exceeds i64::MAX: {err}"),
        })?;
        let params = PullsGetParams {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            pull_number,
        };
        let pr = match self.rest.pulls_get(params).send().await {
            Ok(resp) => resp.into_value(),
            Err(err) => return Err(self.map_rest_error("pulls_get", err).await),
        };
        let head = pr.head.ok_or_else(|| GitHubError::Decode {
            operation: "pulls_get",
            message: "pull request response missing `head` object".to_owned(),
        })?;
        let parsed_number = pr
            .number
            .and_then(|n| u64::try_from(n).ok())
            .unwrap_or(number);
        Ok(PullRequestHead {
            number: parsed_number,
            html_url: pr.html_url.unwrap_or_default(),
            head_ref: head.ref_.unwrap_or_default(),
            head_sha: head.sha.unwrap_or_default(),
            head_repo_full_name: head.repo.and_then(|r| r.full_name),
        })
    }
}

#[cfg(feature = "github-pulls")]
fn pr_summary_from_full(
    operation: &'static str,
    pr: PullRequest,
) -> Result<PullRequestSummary, GitHubError> {
    let number = pr
        .number
        .and_then(|n| u64::try_from(n).ok())
        .ok_or_else(|| GitHubError::Decode {
            operation,
            message: "pull request response missing valid `number`".to_owned(),
        })?;
    let head = pr.head.unwrap_or_default();
    let base = pr.base.unwrap_or_default();
    Ok(PullRequestSummary {
        number,
        html_url: pr.html_url.unwrap_or_default(),
        head_ref: head.ref_.unwrap_or_default(),
        head_sha: head.sha.unwrap_or_default(),
        base_ref: base.ref_.unwrap_or_default(),
    })
}
