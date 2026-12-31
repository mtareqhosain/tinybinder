export PATH := "/opt/homebrew/opt/rustup/bin:" + env("PATH")

check: fmt lint test uitest audit doc

uitest:
    ./uitest/run.sh

fmt:
    cargo fmt --all --check

lint:
    cargo clippy --workspace --all-targets --locked -- -D warnings

test:
    cargo test --workspace --locked

audit:
    cargo deny check
    cargo audit

doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked

bench:
    cargo bench -p tinybinder-core

dev:
    cargo tauri dev

release:
    cargo tauri build
