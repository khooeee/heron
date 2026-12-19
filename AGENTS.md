# Heron

One server binary. It receives OpenTelemetry metrics, traces, and logs over OTLP/gRPC (`:4317`, plaintext or TLS) and OTLP/HTTP (`:4318`, protobuf and JSON), stores them in ClickHouse, and answers `heron trace`, `traces`, `metrics`, `logs`, `slow`, `history`, `query`, and `mcp` with `--service`/`--since`/`--limit`-style filters. Both ingest ports accept an optional bearer token (`--token` or `HERON_TOKEN`) and cap request bodies at 8 MiB; retention is configurable (`--retention` or `HERON_RETENTION`, e.g. `7d`).

## Code map

- `Heron/Protocol.lean`: OTLP wire types generated from the official schemas in `proto/` with Lean-zh/protobuf.
- `Heron/Flatten.lean`: pure flattening of a trace export into stored spans, plus timestamp and JSON-row formatting. This is the part formal proofs target first; proved properties (hex encoding, attribute lookup, JSON escaping, flatten sizes) sit next to the definitions as `theorem`s.
- `Heron/Signals.lean`: pure flattening of metric and log exports into stored rows (gauges, sums, histograms, exponential histograms, summaries; severity mapping), plus their JSON-row formatting and proved severity/lookup properties. `Heron/Duration.lean` and `Heron/Auth.lean` carry proved parse/format and bearer-token properties.
- `Heron/ClickHouse.lean`: ClickHouse over HTTP via `curl`. Creates the `spans`, `metrics`, and `logs` tables and inserts `JSONEachRow`; `migrate` takes the retention in seconds and rewrites each table's TTL. Set `HERON_CLICKHOUSE_URL` and `HERON_CLICKHOUSE_DB` to override the defaults.
- `Heron/Auth.lean`: bearer-token check shared by both ingest paths. `Heron/Server.lean`: gRPC services on `lean-grpc` with per-RPC metadata auth, an 8 MiB message cap, and TLS via `--tls-cert`/`--tls-key`. `Heron/Http.lean`: OTLP/HTTP server on `Std.Http` (HTTP/1.1, plaintext only — terminate TLS at a proxy) with protobuf and JSON bodies and an 8 MiB body cap. `Heron/Query.lean`: CLI queries with flag parsing and formatted output; `Heron/Duration.lean`: `15m`-style durations; `Heron/Mcp.lean`: MCP server over stdio (JSON-RPC via `Lean.Data.Json`) with `list_turns`, `get_trace`, and `compare_windows` tools; `Heron/Compare.lean` holds the windowed turn-comparison and host-metric queries, and `Heron/Json.lean` holds the shared JSON/ClickHouse row helpers. `Main.lean` dispatches `serve` (both listeners; `--port`/`--http-port`/`--token`/`--tls-cert`/`--tls-key`/`--retention`, `HERON_TOKEN`/`HERON_RETENTION` env, `--http-port 0` disables HTTP) and the query commands.
- `Test/Main.lean`: pure tests for flattening, run with `lake build heron-test && ./.lake/build/bin/heron-test`.
- `examples/collector-hostmetrics.yaml`: Collector config that scrapes a machine and sends it here.

`ts` (a span's start) leaves the decoder as Unix nanoseconds in an `Int64` and is stored as `DateTime64(9, 'UTC')`. Inserts use `JSONEachRow` with `async_insert` and are acknowledged after ClickHouse confirms the insert. Retention is the table's TTL.

## Checks

The Lean build needs `protoc` on `PATH` (or set `PROTOC` to one) and OpenSSL for `lean-grpc`.

```sh
export LIBRARY_PATH="$(pkg-config --variable=libdir openssl)"
lake build heron heron-test && ./.lake/build/bin/heron-test
```
