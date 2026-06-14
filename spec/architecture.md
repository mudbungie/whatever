# styx — architecture

styx is a layered LLM harness. It is built the way a LAMP stack is: fully
decomposed into independent processes, each a separate Rust binary, each
speaking only to the layer directly below it.

## Tenet: the filesystem is the message bus

There is no async runtime and no socket IPC. The two motions across every layer
boundary are:

- **Downward (control).** An upper layer drives a lower one by `exec`-ing it as a
  subprocess, handing it the session-directory path and file descriptors for I/O.
  Control flows down through process invocation and arguments.
- **Upward (data).** A lower layer streams its output into a file (an fd it was
  given). The upper layer — and any other observer, e.g. the UI — *watches* that
  file with `inotify` rather than blocking on a pipe. Results are observed, not
  returned.

So control flows down by `exec`; data flows up by file + `inotify`. This
decouples producer from consumer and makes every byte in flight inspectable on
disk. State is never hidden in a process's memory.

## The four layers

Each row talks only to the row below it.

### Adapter — `lm`

A stateless provider filter. Reads a canonical request on stdin, writes a stream
of canonical response events on stdout (`cat request | lm > response`). It is the
only layer that knows a provider or the network exists; it translates the
canonical request to the provider's API and the provider's stream back to
canonical events. Anthropic (Messages API, SSE) is the first target; OpenAI,
local servers, and others slot behind the identical canonical format. It keeps no
state of its own.

### Context manager — `cx`

The keystone. Owns the on-disk session. It assembles the prompt by symlinking
message fragments into an ordered `context/` directory, materializes the
canonical request by `splice()`-ing payload bytes from those fragments into a
`request` file (never buffering bodies in memory), `exec`s `lm` with that request,
and streams `lm`'s response straight into a `response` file. Everything that wants
to watch the turn — `wf`, `ui` — does so via `inotify` on `response`.

### Workflow manager — `wf`

The turn loop. Watches `response` for `tool_use` events, runs the named tool (an
ordinary executable — tools are unix-composable), writes the result back as a new
`tool_result` fragment through `cx`, and reprompts. Loops until the model stops
without a tool call. Subagents are recursion: a child session directory driven by
another `wf`, whose final result becomes the parent's tool result.

### User interface — `ui`

TUI (ratatui) and, later, web (a thin HTTP/SSE server over the same session dir).
Renders by watching the session via `inotify` — streaming tokens appear live
because `cx` streams `lm`'s output to disk as it arrives. User input is written
down to `wf`.

## Boundaries are wire formats, not link-time coupling

The contract between layers is the on-disk/stdio **wire format** (see
[`wire.md`](wire.md)), documented independently of any language. The `styx-proto`
library crate is a convenience Rust implementation of that format, shared to avoid
re-deriving it — but the files are the contract, so a future layer in any language
interoperates.

## Portability

Linux-first: `inotify` and `splice`/`sendfile` are used directly. The file-watch
and zero-copy paths are isolated behind small interfaces so a `kqueue` backend
(BSD/macOS) can be added without touching layer logic. Everything else targets
POSIX.
