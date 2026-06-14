# styx — wire format

Two formats cross the `cx` ↔ `lm` boundary. Both are line-oriented and
inspectable. The reference implementation is the `styx-proto` crate; this
document is authoritative.

## Request (cx → lm): a framed stream

A request is a sequence of **frames**. Each frame is:

```
<header-json>\n
<payload bytes, exactly `len` of them>\n
```

The header line is compact JSON `{"len": <usize>, "header": <Header>}`. `len` is
the payload byte count; the payload that follows is opaque bytes, then a single
`\n` frame terminator. This framing lets `cx` `splice()` message bodies straight
from disk into the request without JSON-escaping or buffering them.

`Header` is an internally-tagged enum (`"kind"`):

| kind | fields | payload |
|------|--------|---------|
| `meta` | — | JSON of the request metadata (provider, model, max_tokens, optional temperature/system, tool defs) |
| `text` | `role` | raw UTF-8 text |
| `tool_use` | `role`, `id`, `name` | raw JSON of the tool input |
| `tool_result` | `role`, `tool_use_id`, `is_error` | raw content bytes |

The first frame **must** be `meta`. Remaining frames are content blocks, each
carrying its `role`. Consecutive frames with the same role coalesce into one
message on read — that is how multi-block messages are reconstructed without
explicit boundary markers.

`role` is one of `system`, `user`, `assistant`, `tool` (lowercase).

## Response (lm → cx): NDJSON events

One JSON object per line, `"type"`-tagged (snake_case). Blank lines are ignored.
The event set is modeled on Anthropic's streaming shape but is provider-neutral:

| type | fields |
|------|--------|
| `message_start` | `model` |
| `text_delta` | `text` |
| `tool_use_start` | `id`, `name` |
| `tool_input_delta` | `partial_json` |
| `content_block_stop` | — |
| `message_stop` | `stop_reason`, `usage` |
| `error` | `message` |

`stop_reason` ∈ `end_turn`, `max_tokens`, `tool_use`, `stop_sequence`.
`usage` is `{ "input_tokens": u64, "output_tokens": u64 }`.

The adapter writes these events as the provider streams; `cx` appends them to the
session's `response` file, where `wf` and `ui` observe them by `inotify`.

## Why a streamable request beats embedding bodies in one JSON blob

A single JSON request would force every message body to be read into memory and
escaped. Framing keeps the strict "never cache payloads in memory" guarantee that
the context layer is built on (see [`ondisk.md`](ondisk.md)): only small headers
are parsed; payload bytes move by zero-copy.
