# styx — development process

Work flows **design/spec → tasks → code → review/retro**, tracked in
[balls](https://crates.io/crates/balls) (`bl`), a git-native task tracker.

## Tasks in balls

The task graph mirrors the layer dependencies: `proto` gates `lm` gates `cx`
gates `wf` gates `ui`, expressed with balls blocker edges (`--needs`,
`--subtask-of`). `scripts/seed-balls.sh` instantiates it; `bl list` shows live
state.

In this repository balls is used as the **task ledger**: the code is developed on
the working branch and pushed there, while balls records the lifecycle. (balls'
native mode squash-delivers to `main`; we keep code on the working branch to
satisfy the repo's branch policy.) Run `scripts/seed-balls.sh` once where balls is
configured.

> Caveat: in the Claude-on-the-web container the ledger could not be instantiated,
> because the environment signs every git commit through a wrapper that rejects
> commits made outside the primary repo context (balls commits inside its own
> clones, and the signing server returns 400). The seed script is the
> version-controlled source of truth for the graph and runs cleanly elsewhere.

## Review / retro

Every feature task carries a `review` close-blocker subtask
(`bl create "review: X" --parent X --blocks close`), so a task cannot close until
its review does. Review is a `/code-review` pass plus a spec-conformance check.
Retro notes ride `bl update <id> -m "..."` and accumulate in `docs/retro.md`.

## The gate: 100% coverage, enforced day one

`hooks/pre-commit` runs the full gate:

```
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
sh scripts/coverage.sh   # 100% functions + zero uncovered lines
```

Because `bl close` runs the repo's `pre-commit` hook as its delivery gate, **a
task literally cannot close with red tests or a coverage gap.** GitHub Actions
(`.github/workflows/ci.yml`) mirrors the same gate. Activate the hook locally with
`make setup`.

### On literal 100%

100% line + function coverage is enforced from the first crate. The architecture
keeps it achievable by pushing I/O to thin edges and keeping logic pure and
table-testable.

`scripts/coverage.sh` requires 100% function coverage and **zero uncovered
lines**, reading the latter from `cargo-llvm-cov --show-missing-lines` (the
accurate per-line report) rather than the summary percentage that
`--fail-under-lines` consumes. The summary's line counter has a known artifact: it
folds in the `?` error arm of an *infallible* `serde_json::to_vec` of our own
types and reports a phantom uncovered line that `--show-missing-lines`, the lcov
export, and the HTML report all agree does not exist. We gate on the metric that
tells the truth.

Where a line is ever genuinely untestable (a raw syscall arm, a `fn main` shim),
the exclusion will be **explicit and reviewed** — recorded here and applied with
`cargo-llvm-cov`'s ignore mechanism rather than by lowering the threshold.

Current line exclusions: none — every executable line in `styx-proto` is covered.
The remaining region-level gaps are error-propagation arms (`?` on serialization
and on writes); the genuinely untestable ones are the infallible serializations
above. We gate on lines + functions, not regions.
