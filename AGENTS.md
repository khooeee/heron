# Heron

Three binaries over one `Heron` library and one ClickHouse database. `heron-ingest` receives OpenTelemetry metrics, traces, and logs over OTLP/gRPC (`:4317`, plaintext or TLS) and OTLP/HTTP (`:4318`, protobuf and JSON) and stores them in ClickHouse. `heron` answers `trace`, `traces`, `metrics`, `logs`, `slow`, `history`, and `query` with `--service`/`--since`/`--limit`-style filters. `heron-mcp` serves `list_turns`, `get_trace`, and `compare_windows` over MCP stdio. Both ingest ports accept an optional bearer token (`--token` or `HERON_TOKEN`) and cap request bodies at 8 MiB; retention is configurable (`--retention` or `HERON_RETENTION`, e.g. `7d`).

## Code map

- `Heron/`: the shared `lean_lib`. `Protocol.lean` holds OTLP wire types generated from the official schemas in `proto/` with Lean-zh/protobuf. `Flatten.lean` is pure flattening of a trace export into stored spans, plus timestamp and JSON-row formatting; proved properties (hex encoding, attribute lookup, JSON escaping, flatten sizes) sit next to the definitions as `theorem`s. `Signals.lean` is the same for metric and log exports (gauges, sums, histograms, exponential histograms, summaries; severity mapping). `Duration.lean` and `Auth.lean` carry proved parse/format and bearer-token properties. `ClickHouse.lean` is ClickHouse over HTTP via `curl`: it creates the `spans`, `metrics`, and `logs` tables and inserts `JSONEachRow`; `migrate` takes the retention in seconds and rewrites each table's TTL. Set `HERON_CLICKHOUSE_URL` and `HERON_CLICKHOUSE_DB` to override the defaults. `Server.lean` is the gRPC services on `lean-grpc` with per-RPC metadata auth, an 8 MiB message cap, and TLS via `--tls-cert`/`--tls-key`. `Http.lean` is the OTLP/HTTP server on `Std.Http` (HTTP/1.1, plaintext only — terminate TLS at a proxy) with protobuf and JSON bodies and an 8 MiB body cap. `Serve.lean` parses `heron-ingest` flags and env, runs `migrate`, and starts both listeners (`--port`/`--http-port`/`--token`/`--tls-cert`/`--tls-key`/`--retention`, `HERON_TOKEN`/`HERON_RETENTION` env, `--http-port 0` disables HTTP). `Compare.lean` holds the windowed turn-comparison and host-metric queries. `Json.lean` holds the shared JSON/ClickHouse row helpers, and `Text.lean` the shared string helpers (`clip`, `isHex`).
- `Ingest/Main.lean`: the `heron-ingest` executable root; delegates to `Heron.Serve.serveArgs`.
- `Cli/Main.lean`: the `heron` executable root; dispatches the query subcommands. `Cli/Query.lean` holds flag parsing and the formatted queries.
- `Mcp/Main.lean`: the `heron-mcp` executable root; serves MCP over stdio. `Mcp/Mcp.lean` is the JSON-RPC loop and tool implementations.
- `Test/Main.lean`: pure tests for flattening, run with `lake build heron-test && ./.lake/build/bin/heron-test`.
- `examples/collector-hostmetrics.yaml`: Collector config that scrapes a machine and sends it here.

`ts` (a span's start) leaves the decoder as Unix nanoseconds in an `Int64` and is stored as `DateTime64(9, 'UTC')`. Inserts use `JSONEachRow` with `async_insert` and are acknowledged after ClickHouse confirms the insert. Retention is the table's TTL.

## Checks

The Lean build needs `protoc` on `PATH` (or set `PROTOC` to one) and OpenSSL for `lean-grpc`.

```sh
export LIBRARY_PATH="$(pkg-config --variable=libdir openssl)"
lake build && ./.lake/build/bin/heron-test
```
