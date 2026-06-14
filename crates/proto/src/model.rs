//! The in-memory model of a canonical request.
//!
//! These types are the convenient shape `cx` and `lm` work with; the framed
//! encoding that actually crosses the boundary lives in [`crate::frame`] and
//! [`crate::request`].

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Who a message is from. Lowercase on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

/// A tool the model may call, advertised in the request metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// Request-level metadata — the payload of the leading `meta` frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequestMeta {
    pub provider: String,
    pub model: String,
    pub max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolDef>,
}

/// One content block within a message.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// Plain text.
    Text(String),
    /// A model request to call a tool; `input` is arbitrary JSON.
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    /// The result handed back for a prior [`Block::ToolUse`].
    ToolResult {
        tool_use_id: String,
        content: String,
        is_error: bool,
    },
}

/// A message: a role and the blocks under it.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub role: Role,
    pub blocks: Vec<Block>,
}

/// A whole request: metadata plus an ordered list of messages.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub meta: RequestMeta,
    pub messages: Vec<Message>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn role_round_trips_lowercase() {
        for (role, wire) in [
            (Role::System, "\"system\""),
            (Role::User, "\"user\""),
            (Role::Assistant, "\"assistant\""),
            (Role::Tool, "\"tool\""),
        ] {
            assert_eq!(serde_json::to_string(&role).unwrap(), wire);
            assert_eq!(serde_json::from_str::<Role>(wire).unwrap(), role);
        }
    }

    #[test]
    fn meta_skips_empty_optionals() {
        let meta = RequestMeta {
            provider: "anthropic".to_string(),
            model: "claude-opus-4-8".to_string(),
            max_tokens: 1024,
            temperature: None,
            system: None,
            tools: Vec::new(),
        };
        let s = serde_json::to_string(&meta).unwrap();
        assert!(!s.contains("temperature"));
        assert!(!s.contains("system"));
        assert!(!s.contains("tools"));
        assert_eq!(serde_json::from_str::<RequestMeta>(&s).unwrap(), meta);
    }

    #[test]
    fn meta_emits_present_optionals_and_tools() {
        let meta = RequestMeta {
            provider: "anthropic".to_string(),
            model: "claude-opus-4-8".to_string(),
            max_tokens: 1024,
            temperature: Some(0.5),
            system: Some("be terse".to_string()),
            tools: vec![ToolDef {
                name: "echo".to_string(),
                description: "echoes input".to_string(),
                input_schema: json!({"type": "object"}),
            }],
        };
        let s = serde_json::to_string(&meta).unwrap();
        assert!(s.contains("temperature"));
        assert!(s.contains("system"));
        assert!(s.contains("echo"));
        assert_eq!(serde_json::from_str::<RequestMeta>(&s).unwrap(), meta);
    }

    #[test]
    fn block_message_request_are_inspectable() {
        // Exercise Debug/Clone/PartialEq on the non-serde model types.
        let blocks = vec![
            Block::Text("hi".to_string()),
            Block::ToolUse {
                id: "t1".to_string(),
                name: "echo".to_string(),
                input: json!({"x": 1}),
            },
            Block::ToolResult {
                tool_use_id: "t1".to_string(),
                content: "ok".to_string(),
                is_error: false,
            },
        ];
        for block in &blocks {
            assert_eq!(block.clone(), *block);
            assert!(!format!("{block:?}").is_empty());
        }

        let msg = Message {
            role: Role::User,
            blocks: blocks.clone(),
        };
        let req = Request {
            meta: RequestMeta {
                provider: "anthropic".to_string(),
                model: "m".to_string(),
                max_tokens: 8,
                temperature: None,
                system: None,
                tools: Vec::new(),
            },
            messages: vec![msg.clone()],
        };
        assert_eq!(msg.clone(), msg);
        assert_eq!(req.clone(), req);
        assert!(format!("{req:?}").contains("Request"));

        let tool = ToolDef {
            name: "echo".to_string(),
            description: "d".to_string(),
            input_schema: json!({}),
        };
        assert_eq!(tool.clone(), tool);
        assert!(format!("{tool:?}").contains("echo"));
    }
}
