//! Zero-subprocess in-process dispatch from MCP `tools/call` and read-only
//! resources through `ctl-core`'s `input-document`, Clap parse, and handler.

use std::ffi::OsString;

use anyhow::Result;
use clap::{CommandFactory, Parser};
use serde_json::{Map, Value, json};

use super::{ERR_INTERNAL, McpServer};
use crate::app::{CommandError, document, error_body};
use crate::catalog::CommandEntry;
use crate::input::Input;
use crate::input::format::JSON as INPUT_JSON;
use crate::model::ErrorBody;
use crate::parser;
use crate::view::records::CapturedMcpState;
use crate::view::{Outcome, Respond};

const USAGE_KIND: &str = "usage";

impl<C, F, T> McpServer<C, F, T>
where
    C: Parser + CommandFactory,
    F: Fn(C) -> Result<T>,
    T: Respond,
{
    pub(super) fn dispatch_tool(
        &self,
        entry: &CommandEntry,
        arguments: &Value,
        progress_token: Option<&Value>,
        notifications: &mut Vec<Value>,
    ) -> Value {
        let cli = match self.parse_in_process(entry, arguments) {
            Ok(cli) => cli,
            Err(body) => return tool_error(&body),
        };
        let reply = match (self.execute)(cli) {
            Ok(reply) => reply,
            Err(error) => return tool_error(&self.handler_error_body(&error)),
        };
        let mut on_progress = |count: usize, _record: &Value| {
            if let Some(token) = progress_token {
                notifications.push(json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/progress",
                    "params": {
                        "progressToken": token,
                        "progress": count,
                    },
                }));
            }
        };
        let captured = match reply.capture_mcp(
            &self.render_options,
            self.policy.max_response_bytes,
            &mut on_progress,
        ) {
            Ok(captured) => captured,
            Err(error) => {
                notifications.clear();
                return tool_error(&self.handler_error_body(&error));
            }
        };
        let (structured, text, outcome, failure) = match captured.state {
            CapturedMcpState::Ready {
                structured,
                text,
                outcome,
                failure,
            } => (structured, text, outcome, failure),
            CapturedMcpState::TooLarge { bytes } => {
                notifications.clear();
                return self.response_too_large(bytes);
            }
        };
        if let Some(failure) = failure {
            notifications.clear();
            return tool_error(&self.handler_error_body(&failure));
        }
        let is_error = matches!(outcome, Outcome::Error);
        let payload = json!({
            "content": [{
                "type": "text",
                "text": text,
            }],
            "structuredContent": structured,
            "isError": is_error,
        });
        self.enforce_response_cap(payload, notifications)
    }

    pub(super) fn dispatch_resource(&self, entry: &CommandEntry) -> Result<String, (i64, String)> {
        let empty = Value::Object(Map::new());
        let cli = self
            .parse_in_process(entry, &empty)
            .map_err(|body| (ERR_INTERNAL, body.message))?;
        let reply = (self.execute)(cli).map_err(|error| (ERR_INTERNAL, error.to_string()))?;
        let mut ignore = |_count: usize, _record: &Value| {};
        let captured = reply
            .capture_mcp(
                &self.render_options,
                self.policy.max_response_bytes,
                &mut ignore,
            )
            .map_err(|error| (ERR_INTERNAL, error.to_string()))?;
        match captured.state {
            CapturedMcpState::Ready {
                structured,
                text: _,
                outcome: _,
                failure: None,
            } => serde_json::to_string_pretty(&structured)
                .map_err(|error| (ERR_INTERNAL, error.to_string())),
            CapturedMcpState::Ready {
                structured: _,
                text: _,
                outcome: _,
                failure: Some(failure),
            } => Err((ERR_INTERNAL, failure.to_string())),
            CapturedMcpState::TooLarge { bytes } => Err((
                ERR_INTERNAL,
                format!(
                    "resource response size ({bytes} bytes) exceeds max_response_bytes ({} bytes)",
                    self.policy.max_response_bytes
                ),
            )),
        }
    }

    fn parse_in_process(
        &self,
        entry: &CommandEntry,
        arguments: &Value,
    ) -> Result<C, Box<ErrorBody>> {
        let mut raw = Vec::with_capacity(entry.path.len().saturating_add(1));
        raw.push(OsString::from(&self.bin));
        for segment in &entry.path {
            raw.push(OsString::from(segment));
        }
        let parse_cmd = parser::apply_defaults(self.command.clone());
        let json_text = serde_json::to_string(arguments).map_err(|error| {
            Box::new(ErrorBody::new(self.bin.as_str(), error.to_string()).code(USAGE_KIND))
        })?;
        let input = Input::new_with_format("arguments", json_text, &INPUT_JSON);
        let reserved: Vec<&str> = self.formats.shorthands().map(|(long, _)| long).collect();
        let joined = document::join_input(
            &parse_cmd,
            &raw,
            input,
            &INPUT_JSON,
            self.input_conflicts,
            &reserved,
        )
        .map_err(|refused| {
            Box::new(error_body::refused_document(&self.bin, refused).code(USAGE_KIND))
        })?;
        let matches = parse_cmd
            .try_get_matches_from(joined.argv())
            .map_err(|error| {
                let selected = parser::parsed_output(self.command.clone(), &raw).matches;
                Box::new(
                    joined
                        .blame(&error)
                        .map_or_else(
                            || {
                                error_body::parse_error(
                                    &self.bin,
                                    &error,
                                    &self.command,
                                    selected.as_ref(),
                                )
                            },
                            |refused| {
                                error_body::refused_input(
                                    &self.bin,
                                    refused,
                                    &error,
                                    &self.command,
                                    selected.as_ref(),
                                )
                            },
                        )
                        .code(USAGE_KIND),
                )
            })?;
        C::from_arg_matches(&matches).map_err(|error| {
            let selected = parser::parsed_output(self.command.clone(), &raw).matches;
            Box::new(
                error_body::parse_error(&self.bin, &error, &self.command, selected.as_ref())
                    .code(USAGE_KIND),
            )
        })
    }

    fn handler_error_body(&self, error: &anyhow::Error) -> ErrorBody {
        let mut body = error_body::handler_error(&self.bin, error);
        if let Some(failure) = CommandError::find(error)
            && let Some(code) = failure.code_name()
        {
            body = body.code(code);
        }
        body
    }

    fn enforce_response_cap(&self, payload: Value, notifications: &mut Vec<Value>) -> Value {
        let cap = self.policy.max_response_bytes;
        if cap == 0 {
            return payload;
        }
        let encoded_len = serde_json::to_vec(&payload).map_or(0, |bytes| bytes.len());
        if encoded_len <= cap {
            return payload;
        }
        notifications.clear();
        self.response_too_large(encoded_len)
    }

    fn response_too_large(&self, bytes: usize) -> Value {
        let cap = self.policy.max_response_bytes;
        let message =
            format!("tool response size ({bytes} bytes) exceeds max_response_bytes ({cap} bytes)");
        let body = ErrorBody::new(self.bin.as_str(), message.clone())
            .code("response_too_large")
            .with_text(message);
        tool_error(&body)
    }
}

fn tool_error(body: &ErrorBody) -> Value {
    let text = body.text().unwrap_or(&body.message);
    let structured = serde_json::to_value(body).unwrap_or_else(|_| {
        json!({
            "bin": body.bin,
            "message": body.message,
        })
    });
    json!({
        "content": [{
            "type": "text",
            "text": text,
        }],
        "structuredContent": structured,
        "isError": true,
    })
}
