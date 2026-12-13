# Common development tasks for op-sdk-rust.
#
# The bridge embeds CPython, so build and test targets need PYO3_PYTHON set to the
# interpreter that has the `onepassword-sdk` distribution installed. The defaults
# below use the local uv virtualenv.

PYTHON          ?= python3
VENV            ?= .venv
VENV_PYTHON     := $(VENV)/bin/python
SDK_VERSION     ?= 0.5.0
PYO3_PYTHON_ENV := PYO3_PYTHON="$(abspath $(VENV_PYTHON))" PATH="$(abspath $(VENV))/bin:$$PATH"
CARGO           ?= cargo

.PHONY: help
help:
	@echo "Targets:"
	@echo "  make install        Create the venv, install the SDK and dev tools"
	@echo "  make build          Build the workspace"
	@echo "  make test           Run all tests (needs OP_SERVICE_ACCOUNT_TOKEN for live)"
	@echo "  make test-live      Run only the live-account tests"
	@echo "  make test-live-cache  Live cache tests (opt-in, few real calls)"
	@echo "  make test-offline   Run only the tests that need no account"
	@echo "  make fmt            Format the code"
	@echo "  make fmt-check      Check formatting"
	@echo "  make lint           Run clippy with warnings as errors"
	@echo "  make check          fmt-check + lint + test-offline"
	@echo "  make audit          cargo audit (RustSec vulnerabilities)"
	@echo "  make deny           cargo deny check (advisories, licenses, bans, sources)"
	@echo "  make security       audit + deny"
	@echo "  make doc            Build the documentation"
	@echo "  make codegen        Regenerate manifest, fixtures and Rust types"
	@echo "  make example        Run the usage example (needs a token)"
	@echo "  make example-env    Build and run the Environments app in example/"
	@echo "  make example-env-test  Unit-test the Environments app"
	@echo "  make coverage       Run tests with llvm coverage and print the summary"
	@echo "  make publish-dry    Verify the crates can be packaged for publish"
	@echo "  make publish        Publish the crates to crates.io in dependency order"
	@echo "  make clean          Remove build output"
	@echo "  make clean-all      Remove build output and the venv"

.PHONY: install
install:
	uv venv $(VENV)
	uv pip install --python $(VENV_PYTHON) "onepassword-sdk==$(SDK_VERSION)" pytest pytest-asyncio
	@echo "Installed. Activate with: . $(VENV)/bin/activate"

.PHONY: build
build:
	$(PYO3_PYTHON_ENV) $(CARGO) build --workspace

.PHONY: test
test:
	$(PYO3_PYTHON_ENV) $(CARGO) test --workspace

# Live tests make real API calls. Cache live tests are opt-in: they need
# OP_LIVE_TESTS=1 as well, and each spends a fixed, small number of calls.
.PHONY: test-live
test-live:
	$(PYO3_PYTHON_ENV) $(CARGO) test -p op-sdk-rust --test live -- --test-threads=1

.PHONY: test-live-cache
test-live-cache:
	OP_LIVE_TESTS=1 $(PYO3_PYTHON_ENV) $(CARGO) test -p op-sdk-rust --test live_cache -- --test-threads=1

.PHONY: test-offline
test-offline:
	$(PYO3_PYTHON_ENV) $(CARGO) test -p op-sdk-rust --test fixtures --test parity --test bridge_stateless --test client_auth

.PHONY: fmt
fmt:
	$(CARGO) fmt --all

.PHONY: fmt-check
fmt-check:
	$(CARGO) fmt --all -- --check

.PHONY: lint
lint:
	$(PYO3_PYTHON_ENV) $(CARGO) clippy --workspace --all-targets -- -D warnings

.PHONY: deny
deny:
	$(CARGO) deny check

.PHONY: audit
audit:
	$(CARGO) audit

# Dependency checks need network access to refresh the advisory database and the
# crates.io index, so they are separate from `check`.
.PHONY: security
security: audit deny

.PHONY: check
check: fmt-check lint test-offline

.PHONY: doc
doc:
	$(PYO3_PYTHON_ENV) $(CARGO) doc --workspace --no-deps

.PHONY: codegen
codegen:
	$(VENV_PYTHON) scripts/dump_python_surface.py > tests/parity/manifest.json
	$(VENV_PYTHON) scripts/gen_fixtures.py crates/op-sdk-rust/tests/fixtures
	$(VENV_PYTHON) scripts/gen_rust_types.py
	$(CARGO) fmt --all

.PHONY: parity-check
parity-check: codegen
	$(CARGO) fmt --all -- --check
	git diff --exit-code -- tests/parity/manifest.json crates/op-sdk-rust-shared/src/types.rs

.PHONY: example
example:
	$(PYO3_PYTHON_ENV) $(CARGO) run -p op-sdk-rust --example usage

# The env-secrets app is a standalone project under example/.
.PHONY: example-env
example-env:
	cd example && VIRTUAL_ENV="$(abspath $(VENV))" $(CARGO) build
	cd example && VIRTUAL_ENV="$(abspath $(VENV))" ../target/debug/env-secrets-example list

.PHONY: example-env-test
example-env-test:
	cd example && $(CARGO) test

.PHONY: coverage
coverage:
	$(PYO3_PYTHON_ENV) bash scripts/coverage.sh

# Dry run tolerates a dirty tree so packaging can be checked before committing.
#
# Dependent crates reference each other by version, so op-sdk-rust-bridge and op-sdk-rust
# can only be dry-run packaged once op-sdk-rust-shared is on crates.io. Set
# PUBLISH_DRY_CRATES to override which crates to check.
PUBLISH_DRY_CRATES ?= op-sdk-rust-shared
.PHONY: publish-dry
publish-dry:
	@for crate in $(PUBLISH_DRY_CRATES); do \
		echo "== packaging $$crate =="; \
		$(PYO3_PYTHON_ENV) $(CARGO) package -p "$$crate" --allow-dirty || exit 1; \
	done
	@echo "Note: dependent crates need the lower-level crate published first."

.PHONY: publish
publish: fmt-check lint
	$(PYO3_PYTHON_ENV) $(CARGO) publish -p op-sdk-rust-shared
	$(PYO3_PYTHON_ENV) $(CARGO) publish -p op-sdk-rust-bridge
	$(PYO3_PYTHON_ENV) $(CARGO) publish -p op-sdk-rust

.PHONY: clean
clean:
	$(CARGO) clean

.PHONY: clean-all
clean-all: clean
	rm -rf $(VENV) target-cov
