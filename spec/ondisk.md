# styx — on-disk layout

All state is on disk, in the open, under the XDG base directories.

## XDG base directories

| Purpose | Base | Fallback |
|---------|------|----------|
| Config | `$XDG_CONFIG_HOME/styx` | `~/.config/styx` |
| Sessions / state | `$XDG_STATE_HOME/styx` | `~/.local/state/styx` |
| Ephemeral fds / locks | `$XDG_RUNTIME_DIR/styx` | `~/.local/state/styx/run` |
| Cache | `$XDG_CACHE_HOME/styx` | `~/.cache/styx` |

## A session

```
$XDG_STATE_HOME/styx/sessions/<id>/
  meta.toml              # provider, model id, max_tokens, identity, params
  messages/              # append-only canonical store, one file per block
    0000-system.md       #   TOML frontmatter + body — the balls fragment format
    0001-user.md
    0002-assistant.md
    0003-tool_result.md
  context/               # the assembled prompt = an ORDERED SET OF SYMLINKS
    0000 -> ../messages/0000-system.md
    0001 -> ../messages/0001-user.md
  request                # materialized framed request for the pending turn
  response               # the adapter's live event stream (grown via fd; tail -f)
  turns/<n>/             # per-turn request + response snapshots (audit trail)
  tools/                 # tool schemas (provided by wf) + tool working area
  subagents/<id>/        # nested sessions — recursion is just a child directory
```

## Message fragments

A fragment is a file with TOML frontmatter delimited by `+++`, then a free-form
body — the same on-disk grammar as a balls task, so the two tools share one
format:

```
+++
role = "user"
type = "text"
+++
What is the airspeed velocity of an unladen swallow?
```

Structured blocks (e.g. a `tool_use` whose input is JSON) put the structured
payload in the body. The context manager stitches frontmatter + body fragments
into the framed request (see [`wire.md`](wire.md)).

## "Never cache in memory", precisely

The guarantee is about *payload* bytes — message bodies and model output, which
are unbounded and stream token-by-token. Those move with `splice` / `sendfile` /
`copy_file_range` straight to file fds; only small metadata (frontmatter, frame
and event headers) is ever parsed into memory. The guarantee bites hardest on the
`response` stream (unbounded) and on context stitching (symlinks + zero-copy, no
body copies at all).
