# Heron

One server binary. It receives OpenTelemetry metrics, traces, and logs, stores them in ClickHouse, and shows host history, requests, and logs from the terminal.

A Lean rewrite is under way alongside the Rust binary. The Lean binary receives traces, metrics, and logs over OTLP/gRPC (`:4317`, plaintext or TLS) and OTLP/HTTP (`:4318`, protobuf and JSON), stores them in ClickHouse, and answers `heron trace`, `traces`, `metrics`, `logs`, `slow`, `history`, `query`, and `mcp` with `--service`/`--since`/`--limit`-style filters. Both ingest ports accept an optional bearer token (`--token` or `HERON_TOKEN`) and cap request bodies at 8 MiB; retention is configurable (`--retention` or `HERON_RETENTION`, e.g. `7d`). The Rust binary remains the full-featured one until the Lean binary catches up.

## Lean code map

- `Heron/Protocol.lean`: OTLP wire types generated from the official schemas in `proto/` with Lean-zh/protobuf.
- `Heron/Flatten.lean`: pure flattening of a trace export into stored spans, plus timestamp and JSON-row formatting. This is the part formal proofs will target first; proved properties (hex encoding, attribute lookup, JSON escaping, flatten sizes) sit next to the definitions as `theorem`s.
- `Heron/Signals.lean`: pure flattening of metric and log exports into stored rows (gauges, sums, histograms, exponential histograms, summaries; severity mapping), plus their JSON-row formatting and proved severity/lookup properties. `Heron/Duration.lean` and `Heron/Auth.lean` carry proved parse/format and bearer-token properties.
- `Heron/ClickHouse.lean`: ClickHouse over HTTP via `curl`. Creates the `spans`, `metrics`, and `logs` tables and inserts `JSONEachRow`; `migrate` takes the retention in seconds and rewrites each table's TTL. Set `HERON_CLICKHOUSE_URL` and `HERON_CLICKHOUSE_DB` to override the defaults. Note the Lean `metrics` schema differs from Rust's (`service` column, `attrs` as `Map` instead of a string), so whichever binary migrates first fixes the table shape — retiring Rust means dropping or migrating a Rust-created `metrics` table.
- `Heron/Auth.lean`: bearer-token check shared by both ingest paths. `Heron/Server.lean`: gRPC services on `lean-grpc` with per-RPC metadata auth, an 8 MiB message cap, and TLS via `--tls-cert`/`--tls-key`. `Heron/Http.lean`: OTLP/HTTP server on `Std.Http` (HTTP/1.1, plaintext only — terminate TLS at a proxy) with protobuf and JSON bodies and an 8 MiB body cap. `Heron/Query.lean`: CLI queries with flag parsing and formatted output; `Heron/Duration.lean`: `15m`-style durations; `Heron/Mcp.lean`: MCP server over stdio (JSON-RPC via `Lean.Data.Json`) with `list_turns`, `get_trace`, and `compare_windows` tools; `Heron/Compare.lean` ports the windowed turn-comparison and host-metric queries, and `Heron/Json.lean` holds the shared JSON/ClickHouse row helpers. `Main.lean` dispatches `serve` (both listeners; `--port`/`--http-port`/`--token`/`--tls-cert`/`--tls-key`/`--retention`, `HERON_TOKEN`/`HERON_RETENTION` env, `--http-port 0` disables HTTP) and the query commands.
- `Test/Main.lean`: pure tests for flattening, run with `lake build heron-test && ./.lake/build/bin/heron-test`.

## Rust code map

- `crates/otlp`: each OTLP export to one Arrow batch. `metrics.rs` keeps gauges and sums and skips histograms and summaries. `spans.rs` and `logs.rs` keep hex IDs and attribute maps (`map.rs`). `severity.rs` fills in log severity names and numbers from each other.
- `crates/store`: ClickHouse over HTTP. `schema.rs` creates the telemetry and alert tables. `history.rs`, `traces.rs`, `trace.rs`, and `logs.rs` are the CLI queries. `comparison.rs` aggregates completed agent turns and tool calls across two windows. `comparison/hosts.rs` matches those turns to host metrics and reports sample coverage. `alerts.rs` stores alert transitions and reads saved comparisons. `table.rs` routes telemetry inserts.
- `crates/serve`: HTTP `:4318` (`/v1/metrics`, `/v1/traces`, `/v1/logs`) and gRPC `:4317` (all three services), bearer token, and TLS when the bind address is not loopback. `ingest.rs` maps a signal to its decoder and table.
- `crates/heron`: one file per command (`serve`, `history`, `traces`, `trace`, `logs`, `query`), plus the `--clickhouse-*` flags and shared formatting.
- `crates/heron/src/mcp.rs`: stdio MCP server for comparing and listing completed agent turns and inspecting a trace.
- `crates/heron/src/alert_rule.rs`: periodic p95 latency rule started by the receiver when configured. `alerts.rs` shows episode history in the CLI.
- `crates/heron/src/web.rs`: loopback dashboard routes for alert history, saved comparisons, and traces. `web/` contains the HTML rendering and styles.
- `examples/collector-hostmetrics.yaml`: Collector config that scrapes a machine and sends it here.

`ts` (a span's start) leaves the decoder as Unix nanoseconds in an `Int64` and is sent to ClickHouse as an Arrow UTC timestamp, stored as `DateTime64(9, 'UTC')`. Writes are acknowledged after ClickHouse confirms the insert (`async_insert` with `wait_for_async_insert`). Retention is the table's TTL.

## Checks

The Lean build needs `protoc` on `PATH` (or set `PROTOC` to one) and OpenSSL for `lean-grpc`.

```sh
export LIBRARY_PATH="$(pkg-config --variable=libdir openssl)"
lake build heron heron-test && ./.lake/build/bin/heron-test
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings
```
