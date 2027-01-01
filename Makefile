ifndef VERBOSE
MAKEFLAGS += --silent
endif

docker_compose := docker compose -f docker/compose.yaml --progress plain

# Runs a cargo command for `wmf-core` without its optional features, and with
# each of them alone. Usage: $(call with_fewer_features,<command>,<arguments>)
define with_fewer_features
for features in "" svg tracing; do \
		cargo $(1) --package wmf-core --no-default-features \
			--features "$$features" $(2) || exit 1; \
	done
endef

.PHONY: ci-suite
ci-suite: spell-check fix fmt lint doc-check udeps wasm wasm-minimal test \
	test-scripts

.PHONY: check
check:
	cargo check --workspace --all-targets --all-features

.PHONY: clean
clean:
	git clean -fdX

# Usage: make compare samples="<dir>..." [base=<ref>] [head=<ref>]
.PHONY: compare
compare:
	node scripts/compare/main.mts \
		$(if $(base),--base "$(base)") \
		$(if $(head),--head "$(head)") \
		$(samples)

.PHONY: doc
doc:
	cargo doc --open --workspace --no-deps

.PHONY: doc-check
doc-check: export RUSTDOCFLAGS := -D warnings
doc-check:
	cargo doc --workspace --no-deps --all-features
	$(call with_fewer_features,doc,--no-deps)

.PHONY: docker-build
docker-build:
	$(docker_compose) build

.PHONY: docker-clean
docker-clean:
	$(docker_compose) down --volumes --remove-orphans

.PHONY: docker-dev
docker-dev:
	$(docker_compose) run --rm dev

.PHONY: fix
fix:
	cargo fix --allow-dirty --allow-staged

.PHONY: fmt
fmt:
	cargo +nightly fmt --all

.PHONY: install-tools
install-tools:
	curl -L --proto '=https' --tlsv1.2 -sSf https://raw.githubusercontent.com/cargo-bins/cargo-binstall/main/install-from-binstall-release.sh | bash
	cargo binstall -y \
		cargo-machete \
		cargo-release \
		cargo-udeps \
		wasm-bindgen-cli \
		wasm-opt \
		wasm-pack

.PHONY: lint
lint: clippy_args := --all-targets -- --no-deps -D warnings
lint:
	cargo clippy --workspace --all-features $(clippy_args)
	$(call with_fewer_features,clippy,$(clippy_args))

# `cargo release` exits with 0 when its prompt is declined or cannot be
# answered, which would report a bump that did not happen.
.PHONY: release
release:
	if [ "$(version)" = "" ]; then \
		echo "release version is required."; \
		exit 1; \
	fi \
	&& if [ "$$(git branch --show-current)" != "master" ]; then \
		echo "release branches must start from master."; \
		exit 1; \
	fi \
	&& git switch -c "release/$(version)" \
	&& cargo release version $(version) --execute --no-confirm \
	&& cargo update --workspace \
	&& echo "Version bumped." \
	&& echo "Commit and open a PR; merging to master triggers the release."

# Usage: make serve [host=<address>]
# Without a host, `serve` would listen on every network interface.
.PHONY: serve
serve: wasm
	pnpm install
	pnpm run serve -l "tcp://$(or $(host),localhost):8080" wasm/dist/

.PHONY: spell-check
spell-check:
	docker run --pull always --rm -v "$(shell pwd):/workdir" \
		ghcr.io/streetsidesoftware/cspell:latest \
			--config .vscode/cspell.json "**"

# `--all-targets` does not include doctests, so they are run as a
# separate step to keep the doc examples compiling. `wmf-wasm` is
# excluded because doctests cannot run against a cdylib-only crate.
.PHONY: test
test:
	cargo test --workspace --all-targets
	cargo test --workspace --exclude wmf-wasm --doc
	$(call with_fewer_features,test)

.PHONY: test-scripts
test-scripts:
	pnpm install --frozen-lockfile
	pnpm exec tsc --project scripts/compare
	node --test "scripts/compare/*.test.mts"

.PHONY: udeps
udeps:
	cargo machete
	cargo +nightly udeps --all-targets

.PHONY: wasm
wasm:
	cd wasm && wasm-pack build \
		--out-dir dist \
		--release \
		--target web \
		-- --locked

# Minimal build with the `tracing` feature stripped. Drops the
# `tracing-wasm` dependency entirely, which yields a noticeably smaller
# bundle for consumers that do not need log output. `console_error_panic_hook`
# is kept so panics still surface in the browser console.
.PHONY: wasm-minimal
wasm-minimal:
	cd wasm && wasm-pack build \
		--out-dir dist-minimal \
		--release \
		--target web \
		-- --locked --no-default-features --features console_error_panic_hook
