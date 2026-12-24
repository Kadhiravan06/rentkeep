set shell := ["bash", "-euo", "pipefail", "-c"]

# Run every quality gate (what CI runs).
check: fmt-check web-check lint test docs-check

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

web-check:
    npm --prefix apps/app run check
    npm --prefix apps/app run test
    npm --prefix apps/app run build

lint:
    cargo clippy --workspace --all-targets -- -D warnings

test:
    cargo test --workspace

docs-check:
    ./scripts/check-docs.sh
