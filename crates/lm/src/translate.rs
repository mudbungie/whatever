//! Translation between the styx canonical format and Anthropic's Messages API.
//!
//! Two directions:
//! - [`request_to_body`]: a canonical [`Request`] → the JSON body of a streaming
//!   Messages request.
//! - [`Translator`]: each Anthropic SSE event (already parsed to a [`Value`]) →
//!   zero or more canonical [`Event`]s.

use serde_json::{json, Map, Value};

use styx_proto::{Block, Event, Request, Role, StopReason, Usage};

/// Build the Anthropic Messages request body for a canonical request.
///
/// `system` messages are folded into the top-level `system` field (Anthropic
/// does not carry a system role in `messages`); every other message becomes a
/// `user`/`assistant` entry with translated content blocks.
pub fn request_to_body(request: &Request) -> Value {
    let mut system = String::new();
    let mut messages: Vec<Value> = Vec::new();

    for message in &request.messages {
        if message.role == Role::System {
            for block in &message.blocks {
                if let Block::Text(text) = block {
                    if !system.is_empty() {
                        system.push('\n');
                    }
                    system.push_str(text);
                }
            }
            continue;
        }
        let role = if message.role == Role::Assistant {
            "assistant"
        } else {
            "user"
        };
        let content: Vec<Value> = message.blocks.iter().map(block_to_value).collect();
        messages.push(json!({ "role": role, "content": content }));
    }

    let mut body = Map::new();
    body.insert("model".to_string(), json!(request.meta.model));
    body.insert("max_tokens".to_string(), json!(request.meta.max_tokens));
    body.insert("stream".to_string(), json!(true));
    body.insert("messages".to_string(), json!(messages));
    if !system.is_empty() {
        body.insert("system".to_string(), json!(system));
    }
    if let Some(temperature) = request.meta.temperature {
        body.insert("temperature".to_string(), json!(temperature));
    }
    if !request.meta.tools.is_empty() {
        let tools: Vec<Value> = request
            .meta
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.input_schema,
                })
            })
            .collect();
        body.insert("tools".to_string(), json!(tools));
    }
    Value::Object(body)
}

fn block_to_value(block: &Block) -> Value {
    match block {
        Block::Text(text) => json!({ "type": "text", "text": text }),
        Block::ToolUse { id, name, input } => {
            json!({ "type": "tool_use", "id": id, "name": name, "input": input })
        }
        Block::ToolResult {
            tool_use_id,
            content,
            is_error,
        } => json!({
            "type": "tool_result",
            "tool_use_id": tool_use_id,
            "content": content,
            "is_error": is_error,
        }),
    }
}

/// Stateful translator for one streaming response. It accumulates the input and
/// output token counts and the stop reason so it can emit the final
/// [`Event::MessageStop`].
pub struct Translator {
    input_tokens: u64,
    output_tokens: u64,
    stop_reason: StopReason,
}

impl Default for Translator {
    fn default() -> Self {
        Self::new()
    }
}

impl Translator {
    /// A fresh translator (stop reason defaults to `end_turn` until a
    /// `message_delta` says otherwise).
    pub fn new() -> Self {
        Self {
            input_tokens: 0,
            output_tokens: 0,
            stop_reason: StopReason::EndTurn,
        }
    }

    /// Translate one Anthropic event into zero or more canonical events.
    pub fn push(&mut self, event: &Value) -> Vec<Event> {
        match str_at(event, "type") {
            "message_start" => {
                if let Some(input) = event
                    .pointer("/message/usage/input_tokens")
                    .and_then(Value::as_u64)
                {
                    self.input_tokens = input;
                }
                let model = event
                    .pointer("/message/model")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                vec![Event::MessageStart { model }]
            }
            "content_block_start" => {
                match event.pointer("/content_block/type").and_then(Value::as_str) {
                    Some("tool_use") => vec![Event::ToolUseStart {
                        id: string_at(event, "/content_block/id"),
                        name: string_at(event, "/content_block/name"),
                    }],
                    _ => vec![],
                }
            }
            "content_block_delta" => match event.pointer("/delta/type").and_then(Value::as_str) {
                Some("text_delta") => vec![Event::TextDelta {
                    text: string_at(event, "/delta/text"),
                }],
                Some("input_json_delta") => vec![Event::ToolInputDelta {
                    partial_json: string_at(event, "/delta/partial_json"),
                }],
                _ => vec![],
            },
            "content_block_stop" => vec![Event::ContentBlockStop],
            "message_delta" => {
                if let Some(reason) = event.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    self.stop_reason = parse_stop_reason(reason);
                }
                if let Some(output) = event
                    .pointer("/usage/output_tokens")
                    .and_then(Value::as_u64)
                {
                    self.output_tokens = output;
                }
                vec![]
            }
            "message_stop" => vec![Event::MessageStop {
                stop_reason: self.stop_reason,
                usage: Usage {
                    input_tokens: self.input_tokens,
                    output_tokens: self.output_tokens,
                },
            }],
            "error" => vec![Event::Error {
                message: event
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error")
                    .to_string(),
            }],
            _ => vec![],
        }
    }
}

fn str_at<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn string_at(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn parse_stop_reason(reason: &str) -> StopReason {
    match reason {
        "max_tokens" => StopReason::MaxTokens,
        "tool_use" => StopReason::ToolUse,
        "stop_sequence" => StopReason::StopSequence,
        _ => StopReason::EndTurn,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use styx_proto::{Message, RequestMeta, ToolDef};

    fn meta() -> RequestMeta {
        RequestMeta {
            provider: "anthropic".to_string(),
            model: "claude-opus-4-8".to_string(),
            max_tokens: 64,
            temperature: None,
            system: None,
            tools: Vec::new(),
        }
    }

    #[test]
    fn body_has_required_fields_and_maps_roles() {
        let request = Request {
            meta: meta(),
            messages: vec![
                Message {
                    role: Role::System,
                    blocks: vec![Block::Text("sys a".to_string())],
                },
                Message {
                    role: Role::System,
                    blocks: vec![Block::Text("sys b".to_string())],
                },
                Message {
                    role: Role::User,
                    blocks: vec![Block::Text("hi".to_string())],
                },
                Message {
                    role: Role::Assistant,
                    blocks: vec![Block::ToolUse {
                        id: "t1".to_string(),
                        name: "search".to_string(),
                        input: json!({"q": 1}),
                    }],
                },
                Message {
                    role: Role::Tool,
                    blocks: vec![Block::ToolResult {
                        tool_use_id: "t1".to_string(),
                        content: "r".to_string(),
                        is_error: false,
                    }],
                },
            ],
        };
        let body = request_to_body(&request);
        assert_eq!(body["model"], json!("claude-opus-4-8"));
        assert_eq!(body["max_tokens"], json!(64));
        assert_eq!(body["stream"], json!(true));
        assert_eq!(body["system"], json!("sys a\nsys b"));
        // system folded out; three real messages remain
        assert_eq!(body["messages"].as_array().unwrap().len(), 3);
        assert_eq!(body["messages"][0]["role"], json!("user"));
        assert_eq!(body["messages"][1]["role"], json!("assistant"));
        assert_eq!(body["messages"][1]["content"][0]["type"], json!("tool_use"));
        // Tool role maps to a user message carrying the tool_result
        assert_eq!(body["messages"][2]["role"], json!("user"));
        assert_eq!(
            body["messages"][2]["content"][0]["type"],
            json!("tool_result")
        );
        assert!(body.get("temperature").is_none());
        assert!(body.get("tools").is_none());
    }

    #[test]
    fn body_includes_temperature_and_tools_when_present() {
        let mut m = meta();
        m.temperature = Some(0.3);
        m.tools = vec![ToolDef {
            name: "echo".to_string(),
            description: "echoes".to_string(),
            input_schema: json!({"type": "object"}),
        }];
        let request = Request {
            meta: m,
            messages: Vec::new(),
        };
        let body = request_to_body(&request);
        assert_eq!(body["temperature"], json!(0.3));
        assert_eq!(body["tools"][0]["name"], json!("echo"));
        assert!(body.get("system").is_none());
        assert_eq!(body["messages"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn non_text_blocks_in_a_system_message_are_ignored() {
        let request = Request {
            meta: meta(),
            messages: vec![Message {
                role: Role::System,
                blocks: vec![
                    Block::Text("hello".to_string()),
                    Block::ToolResult {
                        tool_use_id: "t".to_string(),
                        content: "c".to_string(),
                        is_error: false,
                    },
                ],
            }],
        };
        let body = request_to_body(&request);
        assert_eq!(body["system"], json!("hello"));
        assert_eq!(body["messages"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn block_to_value_covers_text() {
        let v = block_to_value(&Block::Text("x".to_string()));
        assert_eq!(v, json!({"type": "text", "text": "x"}));
    }

    fn push_all(events: &[Value]) -> Vec<Event> {
        let mut t = Translator::default();
        let mut out = Vec::new();
        for e in events {
            out.extend(t.push(e));
        }
        out
    }

    #[test]
    fn a_full_text_stream_translates() {
        let events = vec![
            json!({"type": "message_start", "message": {"model": "claude-opus-4-8", "usage": {"input_tokens": 11}}}),
            json!({"type": "content_block_start", "content_block": {"type": "text"}}),
            json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Hello"}}),
            json!({"type": "content_block_stop"}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 5}}),
            json!({"type": "message_stop"}),
            json!({"type": "ping"}),
        ];
        let out = push_all(&events);
        assert_eq!(
            out,
            vec![
                Event::MessageStart {
                    model: "claude-opus-4-8".to_string()
                },
                Event::TextDelta {
                    text: "Hello".to_string()
                },
                Event::ContentBlockStop,
                Event::MessageStop {
                    stop_reason: StopReason::EndTurn,
                    usage: Usage {
                        input_tokens: 11,
                        output_tokens: 5
                    }
                },
            ]
        );
    }

    #[test]
    fn a_tool_use_stream_translates() {
        let events = vec![
            json!({"type": "content_block_start", "content_block": {"type": "tool_use", "id": "t1", "name": "search"}}),
            json!({"type": "content_block_delta", "delta": {"type": "input_json_delta", "partial_json": "{\"q\":"}}),
            json!({"type": "content_block_delta", "delta": {"type": "other"}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}}),
            json!({"type": "message_stop"}),
        ];
        let out = push_all(&events);
        assert_eq!(
            out,
            vec![
                Event::ToolUseStart {
                    id: "t1".to_string(),
                    name: "search".to_string()
                },
                Event::ToolInputDelta {
                    partial_json: "{\"q\":".to_string()
                },
                Event::MessageStop {
                    stop_reason: StopReason::ToolUse,
                    usage: Usage {
                        input_tokens: 0,
                        output_tokens: 0
                    }
                },
            ]
        );
    }

    #[test]
    fn non_tool_content_block_start_and_unknown_events_emit_nothing() {
        let events = vec![
            json!({"type": "content_block_start", "content_block": {"type": "text"}}),
            json!({"type": "something_new"}),
            json!({"type": "ping"}),
            json!({}), // no type at all
        ];
        assert_eq!(push_all(&events), Vec::<Event>::new());
    }

    #[test]
    fn error_events_translate_with_and_without_a_message() {
        let with = push_all(&[json!({"type": "error", "error": {"message": "overloaded"}})]);
        assert_eq!(
            with,
            vec![Event::Error {
                message: "overloaded".to_string()
            }]
        );
        let without = push_all(&[json!({"type": "error"})]);
        assert_eq!(
            without,
            vec![Event::Error {
                message: "unknown error".to_string()
            }]
        );
    }

    #[test]
    fn message_start_without_usage_or_model_defaults() {
        let out = push_all(&[json!({"type": "message_start", "message": {}})]);
        assert_eq!(
            out,
            vec![Event::MessageStart {
                model: String::new()
            }]
        );
    }

    #[test]
    fn every_stop_reason_parses_with_fallback() {
        assert_eq!(parse_stop_reason("end_turn"), StopReason::EndTurn);
        assert_eq!(parse_stop_reason("max_tokens"), StopReason::MaxTokens);
        assert_eq!(parse_stop_reason("tool_use"), StopReason::ToolUse);
        assert_eq!(parse_stop_reason("stop_sequence"), StopReason::StopSequence);
        assert_eq!(parse_stop_reason("nonsense"), StopReason::EndTurn);
    }
}
