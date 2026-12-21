# heron

A Lean server for macOS and Linux. It receives OpenTelemetry metrics, traces, and logs, stores them in ClickHouse, and shows them from the terminal: each machine's CPU and memory history, recent requests, one request's spans with the log lines written inside them, searchable logs, and agent-turn comparisons over MCP.

Apps and the OpenTelemetry Collector send OTLP over gRPC (`:4317`) and HTTP (`:4318`, protobuf and JSON). Heron does not install an agent of its own. Metrics keep gauges, sums, histograms, and summaries; spans keep timing, status, and attributes but not events or links.

Three binaries share the `Heron` library and the same ClickHouse settings:

- `heron-ingest` receives OTLP and writes to ClickHouse.
- `heron` queries ClickHouse from the terminal.
- `heron-mcp` exposes read-only tools over MCP stdio.

## Build and run

Heron needs a ClickHouse server. On a Mac:

```sh
brew install --cask clickhouse
mkdir -p ~/clickhouse && cd ~/clickhouse
OBJC_DISABLE_INITIALIZE_FORK_SAFETY=YES clickhouse server   # env var works around a macOS 26+ fork crash
```

Then build and start Heron. It creates the `heron` database and its tables if they are missing.

```sh
make dev   # starts ClickHouse if needed, builds, and serves
```

`make dev` leaves an already-running ClickHouse alone, uses `~/clickhouse` for data, and stops the ClickHouse it started on exit. Extra flags go through `ARGS`, e.g. `make dev ARGS="--token secret"`. To run the steps by hand instead:

```sh
lake build
./.lake/build/bin/heron-ingest
```

The build needs OpenSSL for the gRPC server and a version of `protoc` that supports `--retain_options`. CI uses `protoc` 35.0. Put it on `PATH` or set `PROTOC` to its path. Set `LIBRARY_PATH` to the OpenSSL libdir if the linker cannot find it.

HTTP listens on `127.0.0.1:4318` and gRPC on `127.0.0.1:4317`. Loopback does not require a token. Any deployment you expose should set one: `--token` (or `HERON_TOKEN`) enables bearer auth on both ports. Request bodies and gRPC messages cap at 8 MiB. gRPC can serve TLS with `--tls-cert` / `--tls-key`; OTLP/HTTP stays plaintext, so terminate TLS at a proxy for remote clients.

```sh
HERON_TOKEN=replace-me ./.lake/build/bin/heron-ingest \
  --tls-cert cert.pem \
  --tls-key key.pem
```

Retention defaults to 7 days and applies to all telemetry tables. Change it with `--retention` or `HERON_RETENTION`, for example `30d`; `heron-ingest` rewrites existing table TTLs to match.

ClickHouse defaults to `http://127.0.0.1:8123`, database `heron`. Change them with `HERON_CLICKHOUSE_URL` and `HERON_CLICKHOUSE_DB`.

Put the Collector config in `examples/collector-hostmetrics.yaml` on each Mac or Linux machine. Set `host.name` so two machines stay separate. Then:

```sh
heron history --since 1h
heron query --sql "SELECT host, metric, value FROM metrics ORDER BY ts DESC LIMIT 20"
```

Apps send traces and logs to the same ports, at `/v1/traces` and `/v1/logs` over HTTP or the matching gRPC services. Point an OpenTelemetry SDK at it with `OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318`. Then:

```sh
heron traces --since 1h                  # recent requests, newest first
heron traces --errors --min-duration 250ms --service checkout
heron trace <trace-id>                   # spans as a tree, log lines under their span
heron logs --severity warn --grep "card declined"
heron logs --trace <trace-id>
heron metrics --service checkout
heron slow --since 15m                   # slowest spans first
```

To try it without an app, OpenTelemetry's `telemetrygen` sends sample data:

```sh
telemetrygen traces --otlp-insecure --otlp-endpoint 127.0.0.1:4317 --traces 5 --child-spans 3
telemetrygen logs --otlp-insecure --otlp-endpoint 127.0.0.1:4317 --logs 5 --body "hello"
```

`heron query` runs one read-only ClickHouse statement against `metrics`, `spans`, or `logs`. Attributes are maps, for example `attrs['http.route']`. `clickhouse client --database heron` works too.

`system.memory.usage` is bytes. `system.cpu.utilization` is a fraction. `system.cpu.time` is a cumulative sum, shown as the collector sent it.

## Inspect agent turns from Codex

`heron-mcp` exposes read-only tools over stdio using the same ClickHouse settings as the CLI. From a Heron checkout, build the binaries and register it with Codex.

```sh
lake build
codex mcp add heron -- "$PWD/.lake/build/bin/heron-mcp"
```

Start a new Codex session and ask, “Which tool call took the longest in my last completed Birdsong turn? Include the trace ID.”

- `list_turns` searches by service and lookback. It can filter for a minimum duration or for errors, and only includes turns whose root span has arrived.
- `get_trace` takes a trace ID and returns spans linked by parent ID and logs linked by span ID. It returns up to 100 spans and 30 logs and flags truncated results.
- `compare_windows` compares turns completed in two adjacent windows of equal length for one service. It defaults to the last 30 minutes versus the preceding 30 minutes. Pass `window` to change the length or `end_ago` to compare earlier windows. Results include turn counts, the fraction of turns with a failed span, estimated p95 latency, and trace IDs for the slowest examples. Tool slowdowns include counts from both windows so you can see how much data supports each comparison.

`compare_windows` also looks up CPU and memory for the hosts that ran the turns. Use the same `host.name` for agent spans and the Collector on each machine. For each host and window, Heron reports turn count, p95 turn duration, and the average and peak CPU busy fraction and memory used in bytes. Sample counts and the largest gap, including the window edges, show how much of the window the metrics cover. A window with zero samples reports `null` for its average and peak. Heron reports up to ten hosts by turn count and counts turns with no host separately.

Try asking, “Did slower Birdsong turns coincide with higher CPU or memory usage? Show the sample coverage and cite a slow trace.”

## Storage

Each OTLP export is flattened to JSON rows and inserted with `async_insert`, so ClickHouse groups small exports from many machines into larger parts. Writes are acknowledged after ClickHouse confirms the insert; if the insert fails, for example because ClickHouse is down, ingest returns HTTP 503 or gRPC `UNAVAILABLE` and the Collector retries.

Each signal has a MergeTree table partitioned by day. `metrics` is sorted by host, metric, and time. `spans` is sorted by service, operation, and time. `logs` is sorted by service and time. `spans` and `logs` have a bloom filter on `trace_id`, so opening one trace skips most of the data. Rows older than the retention window are dropped a day at a time.
