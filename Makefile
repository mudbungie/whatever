.PHONY: setup check fmt clippy test cov clean

# One-time developer setup: activate the committed git hooks and the coverage
# tooling the gate depends on.
setup:
	git config core.hooksPath hooks
	rustup component add llvm-tools-preview
	cargo install cargo-llvm-cov --locked || true

# The full gate, identical to the pre-commit hook and CI.
check: fmt clippy cov

fmt:
	cargo fmt --all --check

clippy:
	cargo clippy --all-targets --all-features -- -D warnings

test:
	cargo test --workspace

cov:
	sh scripts/coverage.sh

clean:
	cargo clean
