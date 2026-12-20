# One-command dev loop: ClickHouse + build + serve.
#   make dev                     # start ClickHouse (if needed), build, serve
#   make dev ARGS="--token x"    # extra args go to `heron serve`
#
# ClickHouse data lives in ~/clickhouse, same as the README setup.
# A running ClickHouse on :8123 is left alone and not stopped on exit.
# OBJC_DISABLE_INITIALIZE_FORK_SAFETY works around a ClickHouse watchdog-fork
# crash on macOS 26+ (ObjC runtime aborts in the forked child).

CLICKHOUSE_DIR ?= $(HOME)/clickhouse
CLICKHOUSE_URL ?= http://127.0.0.1:8123
BIN := ./.lake/build/bin/heron
OPENSSL_LIBDIR := $(shell pkg-config --variable=libdir openssl)

.PHONY: dev build test clickhouse serve

dev:
	@CH_PID=""; \
	trap 'kill $$CH_PID 2>/dev/null' EXIT INT TERM; \
	if curl -sf $(CLICKHOUSE_URL)/ping >/dev/null 2>&1; then \
		echo "clickhouse already running"; \
	else \
		mkdir -p $(CLICKHOUSE_DIR); \
		echo "starting clickhouse (data in $(CLICKHOUSE_DIR))"; \
		(cd $(CLICKHOUSE_DIR) && export OBJC_DISABLE_INITIALIZE_FORK_SAFETY=YES && exec clickhouse server) & CH_PID=$$!; \
		for i in $$(seq 1 60); do \
			curl -sf $(CLICKHOUSE_URL)/ping >/dev/null 2>&1 && break; \
			sleep 1; \
		done; \
		curl -sf $(CLICKHOUSE_URL)/ping >/dev/null 2>&1 || { \
			echo "clickhouse did not come up" >&2; exit 1; \
		}; \
	fi; \
	LIBRARY_PATH="$(OPENSSL_LIBDIR)" lake build heron && $(BIN) serve $(ARGS)

clickhouse:
	@mkdir -p $(CLICKHOUSE_DIR)
	cd $(CLICKHOUSE_DIR) && OBJC_DISABLE_INITIALIZE_FORK_SAFETY=YES clickhouse server

build:
	LIBRARY_PATH="$(OPENSSL_LIBDIR)" lake build heron

serve: build
	$(BIN) serve $(ARGS)

test:
	lake build heron-test && ./.lake/build/bin/heron-test
