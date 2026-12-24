CARGO ?= cargo
LIMIT ?= 3

.PHONY: help
help: ## Display this help
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | sort | awk 'BEGIN {FS = ":.*?## "}; {printf "\033[36m%-30s\033[0m %s\n", $$1, $$2}'

.PHONY: all
all: help

.PHONY: build
build: ## Build the project
	$(CARGO) build --locked

.PHONY: run
run: ## Play the game from ./data
	$(CARGO) run --locked -p ocr-game --release -- --data ./data $(ARGS)

.PHONY: fetch
fetch: ## Fetch failed job snapshots into ./data (override with LIMIT=N)
	$(CARGO) run --locked -p ocr-cli --release -- fetch --limit $(LIMIT) --data ./data $(ARGS)

.PHONY: trailer
trailer: ## Record the trailer when tools/trailer.sh exists
	@if [ -x tools/trailer.sh ]; then tools/trailer.sh; else echo "tools/trailer.sh not found; skipping trailer recording"; fi

.PHONY: record-trailer
record-trailer: trailer

.PHONY: test-unit
test-unit: ## Run all tests without coverage analysis and without style checks
	$(CARGO) test --locked --all-targets

.PHONY: check-fmt
check-fmt: ## Check Rust formatting
	$(CARGO) fmt --all --check

.PHONY: check-clippy
check-clippy: ## Run Clippy linting with warnings as errors
	$(CARGO) clippy --locked --all-targets -- -D warnings

.PHONY: tidy
tidy: ## Format code and fix linting issues
	$(CARGO) fmt --all
	$(CARGO) clippy --all-targets --fix --allow-dirty --allow-staged -- -D warnings

.PHONY: check-lock
check-lock: ## Verify Cargo.lock is in sync with Cargo.toml
	$(CARGO) metadata --locked --format-version 1 >/dev/null

.PHONY: check-security
check-security: ## Check dependencies for advisories, licenses, and banned crates
	cargo deny check

# aggregate targets

.PHONY: check-doc
check-doc: ## Check Rust documentation builds without warnings
	RUSTDOCFLAGS="-D warnings" $(CARGO) doc --locked --no-deps

.PHONY: check-yaml
check-yaml: ## Lint YAML assets
	yamllint .github/workflows/*.yml .github/dependabot.yml .mergify.yml .pre-commit-config.yaml .yamllint.yml

.PHONY: check-actions
check-actions: ## Lint GitHub Actions workflows
	actionlint

.PHONY: check-static
check-static: ## Lint YAML and GitHub Actions workflows
	@$(MAKE) -j check-yaml check-actions

.PHONY: check-msrv
check-msrv: ## Check build with the minimum supported Rust 1.97.1 toolchain
	cargo +1.97.1 check --locked --all-targets

.PHONY: checkstyle
checkstyle: ## Run fast style and static analysis checks
	@$(MAKE) -j check-fmt check-clippy check-lock check-doc

.PHONY: coverage
coverage: ## Run tests with 100% line coverage gate for ocr-core and ocr-cli
	$(CARGO) llvm-cov --locked -p ocr-core --all-targets --fail-under-lines 100
	$(CARGO) llvm-cov --locked -p ocr-cli --all-targets --fail-under-lines 100

.PHONY: test
test: ## Run all tests with style, security, static checks
	@$(MAKE) -j test-unit checkstyle check-security check-static

.PHONY: setup-hooks
setup-hooks: ## Install pre-commit git hooks
	pre-commit install --install-hooks -t commit-msg -t pre-commit
