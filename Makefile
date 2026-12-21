.PHONY: run run-daemon run-daemon-bootstrap watch-daemon-bootstrap check test clippy lint-proto lint build

run-daemon:
	cargo run -- $(ARGS)

run-daemon-bootstrap:
	cargo run -- --no-bootstrap $(ARGS)

watch-daemon-bootstrap:
	watchexec --restart -e rs,toml -- cargo run -- --no-bootstrap $(ARGS)

check:
	cargo check --workspace

test:
	cargo test --workspace

clippy:
	cargo clippy --workspace --all-targets

lint-proto:
	buf lint

lint: clippy lint-proto

build:
	cargo build --workspace
