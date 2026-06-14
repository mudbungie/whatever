# styx

A layered LLM harness, built the unix way: each layer is a separate Rust
binary, all state lives on disk, and **the filesystem is the message bus**.
Control flows *down* by `exec`; data flows *up* by streaming into files that
downstream layers watch with `inotify`. There is no async runtime and no socket
IPC — concurrency is processes and the kernel, and every byte in flight is a
file you can `cat`.

## The layers

Each layer talks only to the one below it.

| Layer | Binary | Job |
|-------|--------|-----|
| Adapter | `lm` | Stateless provider filter: canonical request on stdin → response events on stdout. The only layer that knows a provider (Anthropic first) or the network exists. |
| Context | `cx` | Stitches content by symlinking message fragments into an ordered directory, splices the assembled request to `lm`, and streams the response to a file. Owns the session dir. |
| Workflow | `wf` | The turn loop: runs tool calls, reprompts, and spawns subagents (each a nested session). |
| UI | `ui` | TUI / web. Renders by watching the session dir; sends user input down to `wf`. |

## Design tenets

- **State is on disk, in the open.** Sessions live under `$XDG_STATE_HOME/styx`
  as plain directories of TOML-fronted markdown fragments. Inspect a live run
  with `ls`, `cat`, and `tail -f`.
- **Stitch, don't copy.** A context is an ordered set of symlinks; assembling a
  prompt moves links and `splice()`s payload bytes — never buffers them.
- **Strict XDG + POSIX.** Linux-first for `inotify`; the watch layer is isolated
  so other backends can be added.
- **100% test coverage, enforced day one** (see `spec/process.md`).

See [`spec/`](spec/) for the architecture, wire format, on-disk layout, and the
balls-driven development process.

## Build

```sh
make setup    # activate hooks + coverage tooling (one time)
make check    # fmt + clippy + 100% coverage gate
```

## License

MIT — see [LICENSE](LICENSE).
