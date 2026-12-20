CARGO_TARGET_DIR ?=
DOCKER_RUN := docker compose run --rm $(if $(CARGO_TARGET_DIR),-e CARGO_TARGET_DIR=$(CARGO_TARGET_DIR)) dev
INSTALL_BIN ?= $(HOME)/.local/bin

.DEFAULT_GOAL := help
.PHONY: help build install fmt fmt-check clippy test check clean

help: ## Show available targets
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-12s\033[0m %s\n", $$1, $$2}'

build: ## Build release binary in Docker (target/release/make-agy)
	$(DOCKER_RUN) cargo build --release

install: ## Build and install make-agy to $(INSTALL_BIN)
	docker compose run --rm dev cargo build --release
	install -Dm755 target/release/make-agy $(INSTALL_BIN)/make-agy

fmt: ## Format Rust code
	$(DOCKER_RUN) cargo fmt --all

fmt-check: ## Check formatting without modifying files
	$(DOCKER_RUN) cargo fmt --all --check

clippy: ## Run clippy with -D warnings
	$(DOCKER_RUN) cargo clippy --all-targets --all-features -- -D warnings

test: ## Run all unit and integration tests
	$(DOCKER_RUN) cargo test --all-targets

check: fmt-check clippy test ## Run fmt-check, clippy, and test

clean: ## Remove host target/ directory
	rm -rf target
