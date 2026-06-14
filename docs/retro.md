# Retro log

Short notes after each phase: what landed, what surprised us, what to change.

## Phase 0 — substrate

- Repo reset to a Cargo workspace; `LICENSE` preserved.
- Coverage gate (`fmt` + `clippy` + 100% `llvm-cov`) wired into `hooks/pre-commit`,
  the Makefile, and CI. Because balls runs the repo pre-commit hook on `bl close`,
  the same gate guards task delivery.
- balls task graph captured as `scripts/seed-balls.sh`, mirroring the layer
  dependency order. The graph could not be instantiated in the web container: the
  environment's commit-signing wrapper rejects the commits balls makes in its own
  clones (signing server 400). The seed script runs cleanly where balls is
  configured.
- Coverage gate reads line coverage from `--show-missing-lines` (the truthful
  per-line report), not the summary `%`, which intermittently miscounts an
  infallible `?` arm by one. `scripts/coverage.sh` is the single gate entry point.

## Phase 1 — proto

- `styx-proto`: the framed-request codec and NDJSON response events from
  `spec/wire.md`, at 100% line + function coverage with no exclusions.
