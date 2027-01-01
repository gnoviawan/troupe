//! figcraft's agent surface in the host `troupe` MCP child (spine AD-18,
//! AD-21): its tools, resources and prompts, answered by `figcraft-mcp` itself
//! over a [`Bridge`].
//!
//! The tool list is read from `figcraft_mcp::tool_definitions()` at runtime
//! rather than mirrored as `#[tool]` functions (SPEC Q6), so names, schemas and
//! descriptions are the pinned crate's and cannot drift. Resources and prompts
//! go through figcraft's own JSON-RPC handler for the same reason.
//!
//! `Bridge` blocks on std sockets and the child runs a current-thread runtime,
//! so every figcraft call runs on a blocking thread.

use figcraft_mcp::{Backend, ToolResult};
use rmcp::model::{CallToolResult, ContentBlock, ErrorCode, Tool};
use rmcp::ErrorData;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::acp::host_mcp::bridge::Bridge;
use crate::acp::host_mcp::canvas_policy::EXPORT_FRAMES_PDF;
use crate::acp::host_mcp::child::ChildConfig;

/// Prefixed to every canvas tool's description. Some MCP clients never show
/// the server `instructions` to the model, and upstream's descriptions call
/// the editor "FigCraft", so without this an agent cannot tell that
/// `create_node` or `run_command` draw on the project's canvas.
pub const DESCRIPTION_TAG: &str = "Troupe Canvas (this project's design canvas, a .figcraft \
document; change it only through these tools, never by editing files): ";

/// The canvas section of the session `instructions`, followed by figcraft's
/// own guide to its tools.
const CANVAS_GUIDE: &str = "Design canvas (Troupe Canvas, a Figma-class editor on design.figcraft): \
for designs, mockups, wireframes or screens \"on the canvas\", use create_node, set_properties, \
list_commands, run_command, batch, list_issues, inspect_document, get_node, design_context, \
select, screenshot, export, undo and redo (pointer, key, type_text and inspect_ui need the canvas on screen). \
wait_for_changes returns new comment events only (up to `timeoutMs`, 20 s default / 25 s max; \
pass `cursor` as `after`). save_file saves the document (path ignored). Do not create or edit \
.figcraft, .pen or .op files on disk, do not call open_file, and do not look for other design tools: \
these tools are the canvas. On CANVAS_CLOSED, ask the user to open it with the Canvas button in \
Troupe's left rail, then retry. Before your first canvas edit, call read_canvas_guide (no topic, \
then canvas-basics, working-protocol and the matching domain guide); with no brand, call \
get_canvas_style, run its apply batch and name the style. FigCraft's own guide follows.";

/// The canvas part of the session `instructions`.
#[must_use]
pub fn instructions() -> String {
    format!("{CANVAS_GUIDE}\n\n{}", figcraft_mcp::INSTRUCTIONS)
}

/// What figcraft's `export` description says about `path`, and what Troupe
/// does with it instead.
const EXPORT_PATH_UPSTREAM: &str = "(absolute path recommended)";
const EXPORT_PATH_TERMUL: &str =
    "(a path relative to the project; Troupe writes only inside the project and may replace a file there)";

/// Troupe's own options of `export`: every top-level frame of a page as one
/// PDF, which figcraft offers only as a command. A command cannot write a file
/// here, and that PDF is often too large to answer inline.
const FRAMES_PDF: &str = "framesPdf";
const PAGE: &str = "page";
const FRAMES_PDF_DESCRIPTION: &str = " With `framesPdf: true` it exports every top-level frame of a \
page (`page`, default the current one) as one PDF instead, a page per frame in reading order. It then \
takes only `path` and the PDF print options.";
/// What the export behind [`FRAMES_PDF`] takes of `export`'s own arguments.
const FRAMES_PDF_TAKES: [&str; 5] = ["path", "bleed", "cropMarks", "bleedMarks", "cmyk"];

/// Troupe's canvas holds one document, so the multi-document `document`
/// argument is neither advertised nor forwarded: an agent that copies
/// `inspect_document`'s `name` into it would get "no open document".
const DOCUMENT_ARGUMENT: &str = "document";

/// figcraft's tools as rmcp definitions, each description prefixed with
/// [`DESCRIPTION_TAG`]. figcraft marks `export` read-only, but with a `path`
/// Troupe writes (and may replace) a project file, so it is advertised as
/// destructive, and its description no longer asks for an absolute path,
/// which Troupe refuses. It also takes [`FRAMES_PDF`].
#[must_use]
pub fn tools() -> Vec<Tool> {
    figcraft_mcp::tool_definitions()
        .into_iter()
        .map(|mut definition| {
            let export = definition["name"] == "export";
            if let Some(properties) = definition
                .pointer_mut("/inputSchema/properties")
                .and_then(Value::as_object_mut)
            {
                properties.remove(DOCUMENT_ARGUMENT);
                if export {
                    properties.insert(
                        FRAMES_PDF.to_string(),
                        json!({"type": "boolean", "description": "Every top-level frame of a page as one PDF, a page per frame"}),
                    );
                    properties.insert(
                        PAGE.to_string(),
                        json!({"anyOf": [{"type": "integer"}, {"type": "string"}], "description": "With `framesPdf`: the page's id (default the current page)"}),
                    );
                }
            }
            if let Some(Value::String(description)) = definition.get_mut("description") {
                if export {
                    *description = description.replace(EXPORT_PATH_UPSTREAM, EXPORT_PATH_TERMUL);
                    description.push_str(FRAMES_PDF_DESCRIPTION);
                }
                description.insert_str(0, DESCRIPTION_TAG);
            }
            if export {
                if let Some(annotations) = definition
                    .get_mut("annotations")
                    .and_then(Value::as_object_mut)
                {
                    annotations.insert("readOnlyHint".to_string(), Value::Bool(false));
                    annotations.insert("destructiveHint".to_string(), Value::Bool(true));
                }
            }
            definition
        })
        .filter_map(
            |definition| match serde_json::from_value::<Tool>(definition) {
                Ok(tool) => Some(tool),
                Err(error) => {
                    eprintln!("[host-mcp-child] skipped a figcraft tool definition: {error}");
                    None
                }
            },
        )
        .collect()
}

/// Run one figcraft tool against the session's canvas. Every failure is a
/// tool error the agent reads, as in figcraft's own server.
pub async fn call_tool(
    config: ChildConfig,
    name: String,
    mut arguments: Value,
) -> CallToolResult {
    if let Some(arguments) = arguments.as_object_mut() {
        arguments.remove(DOCUMENT_ARGUMENT);
    }
    let ran = tokio::task::spawn_blocking(move || {
        let mut bridge = Bridge::new(config).with_tool(&name);
        let frames_pdf = match name.as_str() {
            "export" => take_frames_pdf(&mut arguments),
            _ => Ok(None),
        };
        let result = match frames_pdf {
            Ok(None) => figcraft_mcp::call_tool(&mut bridge, &name, &arguments),
            Ok(Some(params)) => bridge
                .call(
                    "engine.execute",
                    json!({"command": EXPORT_FRAMES_PDF, "params": params}),
                )
                .map_or_else(ToolResult::error, |reply| ToolResult::json(&reply)),
            Err(refused) => ToolResult::error(refused),
        };
        result.to_value()
    })
    .await;
    let result = match ran {
        Ok(value) => complete::<CallToolResult>(value)
            .map_err(|error| format!("the canvas tool returned an unreadable result: {error}")),
        Err(error) => Err(format!("the canvas tool stopped: {error}")),
    };
    result.unwrap_or_else(|message| CallToolResult::error(vec![ContentBlock::text(message)]))
}

/// Take [`FRAMES_PDF`] and [`PAGE`] out of the arguments of `export`. Answers
/// the params of [`EXPORT_FRAMES_PDF`], or `None` for any other export.
fn take_frames_pdf(arguments: &mut Value) -> Result<Option<Value>, String> {
    let Some(given) = arguments.as_object_mut() else {
        return Ok(None);
    };
    given.retain(|_, value| !value.is_null());
    let page = given.remove(PAGE);
    match given.remove(FRAMES_PDF) {
        Some(Value::Bool(true)) => {}
        None | Some(Value::Bool(false)) if page.is_some() => {
            return Err("`page` goes with `framesPdf: true`; to export layers, pass `ids`".into())
        }
        None | Some(Value::Bool(false)) => return Ok(None),
        Some(_) => return Err("`framesPdf` must be true or false".into()),
    }
    let format = given.get("format").and_then(Value::as_str);
    if format.is_some_and(|format| format.eq_ignore_ascii_case("pdf")) {
        given.remove("format");
    }
    let others: Vec<String> = given
        .keys()
        .filter(|name| !FRAMES_PDF_TAKES.contains(&name.as_str()))
        .map(|name| format!("`{name}`"))
        .collect();
    if !others.is_empty() {
        return Err(format!(
            "`framesPdf` exports every frame of a page as a PDF, so it does not take {}",
            others.join(", ")
        ));
    }
    if given.get("path").is_some_and(|path| !path.is_string()) {
        return Err("`path` must be a string".into());
    }
    if let Some(page) = page {
        // The editor would take one it cannot read for the current page.
        let id = figcraft_engine::params::id_of(&page);
        let id = id.ok_or_else(|| format!("{page} is not a page id"))?;
        given.insert(PAGE.to_string(), Value::from(id.0));
    }
    Ok(Some(arguments.take()))
}

/// One resources or prompts request, answered by figcraft's own server.
pub async fn request<T>(
    config: ChildConfig,
    method: &'static str,
    params: Value,
) -> Result<T, ErrorData>
where
    T: DeserializeOwned,
{
    let reply = tokio::task::spawn_blocking(move || {
        let bridge = Bridge::new(config).with_tool(method);
        figcraft_mcp::Server::new(Box::new(bridge)).handle(json!({
            "jsonrpc": "2.0",
            "id": 0,
            "method": method,
            "params": params,
        }))
    })
    .await
    .map_err(|error| ErrorData::internal_error(format!("{method} stopped: {error}"), None))?
    .ok_or_else(|| ErrorData::internal_error(format!("{method} gave no reply"), None))?;
    if let Some(error) = reply.get("error") {
        let code = error
            .get("code")
            .and_then(Value::as_i64)
            .and_then(|code| i32::try_from(code).ok())
            .unwrap_or(ErrorCode::INTERNAL_ERROR.0);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("figcraft request failed")
            .to_string();
        return Err(ErrorData::new(ErrorCode(code), message, None));
    }
    complete(reply.get("result").cloned().unwrap_or(Value::Null)).map_err(|error| {
        ErrorData::internal_error(
            format!("{method} returned an unreadable result: {error}"),
            None,
        )
    })
}

/// figcraft speaks MCP 2025-06-18, which has no `resultType`; rmcp clears it
/// again for clients on older revisions.
fn complete<T: DeserializeOwned>(mut result: Value) -> Result<T, serde_json::Error> {
    if let Some(fields) = result.as_object_mut() {
        fields
            .entry("resultType")
            .or_insert_with(|| Value::String("complete".to_string()));
    }
    serde_json::from_value(result)
}

#[cfg(test)]
#[path = "canvas_tools_tests.rs"]
mod tests;
