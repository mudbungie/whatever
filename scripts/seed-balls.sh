#!/bin/sh
# Seed the styx task ledger in balls (`bl`).
#
# The graph mirrors the layer dependency order from spec/architecture.md:
# proto gates lm gates cx gates wf gates ui. Each layer is a child of the epic
# (`--subtask-of`, which also gates the epic's close on it) and depends on the
# layer(s) below via `--needs` (which gates `claim`). The two phases delivered
# first carry an explicit review close-gate.
#
# Run once, in the project repo, where balls is configured. It is NOT idempotent:
# `bl create` mints a fresh id each run, so re-running duplicates the graph.
#
# Note: in the Claude-on-the-web container this could not be run, because the
# environment's commit-signing wrapper rejects the commits balls makes in its own
# clones (signing server returns 400). It runs cleanly wherever git commit
# signing is unrestricted or disabled.
set -eu

ID=claude-opus

bl prime --as "$ID"

E=$(bl create "styx: layered LLM harness over the filesystem" --as "$ID")

F=$(bl create "Phase 0: workspace, coverage gate, specs, CI" \
        --subtask-of "$E" --as "$ID")
P1=$(bl create "proto: canonical wire types + framing codec" \
        --subtask-of "$E" --needs "$F" --as "$ID")
P2=$(bl create "lm: Anthropic adapter (stdin->stdout filter)" \
        --subtask-of "$E" --needs "$P1" --as "$ID")
P3=$(bl create "cx: context manager (symlink stitch, splice, inotify)" \
        --subtask-of "$E" --needs "$P1" --as "$ID")
P4=$(bl create "wf: workflow manager (tools, reprompt, subagents)" \
        --subtask-of "$E" --needs "$P3" --needs "$P2" --as "$ID")
bl create "ui: TUI then web" \
        --subtask-of "$E" --needs "$P4" --as "$ID"

# Review gates for the phases delivered in the first push.
bl create "review: Phase 0 substrate" --parent "$F" --blocks close --as "$ID"
bl create "review: proto crate" --parent "$P1" --blocks close --as "$ID"

bl list
