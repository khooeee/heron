# heron

A Rust server for macOS and Linux. It receives OpenTelemetry metrics, traces, and logs, stores them in ClickHouse, and shows them from the terminal: each machine's CPU and memory history, recent requests, one request's spans with the log lines written inside them, and searchable logs.

Apps and the OpenTelemetry Collector send OTLP. Heron does not install an agent of its own. Metrics keep gauges and sums; spans keep timing, status, and attributes but not events or links.

## Run it

Heron needs a ClickHouse server. On a Mac:

```sh
brew install --cask clickhouse
mkdir -p ~/clickhouse && cd ~/clickhouse && clickhouse server
```

Then start Heron. It creates the `heron` database and its tables if they are missing.

```sh
cargo run --release -p heron -- serve
```

HTTP listens on `127.0.0.1:4318` and gRPC on `127.0.0.1:4317`. Loopback does not require a token. Any other bind address requires `HERON_TOKEN` (or `--token`) and `--tls-cert` / `--tls-key`.

```sh
HERON_TOKEN=replace-me cargo run --release -p heron -- serve \
  --listen 0.0.0.0 \
  --tls-cert cert.pem \
  --tls-key key.pem
```

ClickHouse defaults to `http://localhost:8123`, user `default`, no password, database `heron`. Change them with `--clickhouse-url`, `--clickhouse-user`, `--clickhouse-database`, and `HERON_CLICKHOUSE_PASSWORD`. Each flag also reads `HERON_CLICKHOUSE_*` from the environment.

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
```

To try it without an app, OpenTelemetry's `telemetrygen` sends sample data:

```sh
go install github.com/open-telemetry/opentelemetry-collector-contrib/cmd/telemetrygen@latest
telemetrygen traces --otlp-insecure --otlp-endpoint 127.0.0.1:4317 --traces 5 --child-spans 3
telemetrygen logs --otlp-insecure --otlp-endpoint 127.0.0.1:4317 --logs 5 --body "hello"
```

`heron query` runs one read-only ClickHouse statement against `metrics`, `spans`, or `logs`. Attributes are maps, for example `attrs['http.route']`. `clickhouse client --database heron` works too.

`system.memory.usage` is bytes. `system.cpu.utilization` is a fraction. `system.cpu.time` is a cumulative sum, shown as the collector sent it.

## Inspect agent turns from Codex

`heron mcp` exposes read-only tools over stdio using the same ClickHouse settings as the CLI. From a Heron checkout, build the binary and register it with Codex.

```sh
cargo build --release -p heron
codex mcp add heron -- "$PWD/target/release/heron" mcp
```

Start a new Codex session and ask, “Which tool call took the longest in my last completed Birdsong turn? Include the trace ID.”

- `list_turns` searches by service and lookback. It can filter for a minimum duration or for errors, and only includes turns whose root span has arrived.
- `get_trace` takes a trace ID and returns spans linked by parent ID and logs linked by span ID. It returns up to 100 spans and 30 logs and flags truncated results.
- `compare_windows` compares turns completed in two adjacent windows of equal length for one service. It defaults to the last 30 minutes versus the preceding 30 minutes. Pass `window` to change the length or `end_ago` to compare earlier windows. Results include turn counts, the fraction of turns with a failed span, estimated p95 latency, and trace IDs for the slowest examples. Tool slowdowns include counts from both windows so you can see how much data supports each comparison.

`compare_windows` also looks up CPU and memory for the hosts that ran the turns. Use the same `host.name` for agent spans and the Collector on each machine. For each host and window, Heron reports turn count, p95 turn duration, and the average and peak CPU busy fraction and memory used in bytes. Sample counts and the largest gap, including the window edges, show how much of the window the metrics cover. A window with zero samples reports `null` for its average and peak. Heron reports up to ten hosts by turn count and counts turns with no host separately.

Try asking, “Did slower Birdsong turns coincide with higher CPU or memory usage? Show the sample coverage and cite a slow trace.”

## Latency alerts

Enable the alert evaluator on the receiver with `heron serve --alert-service birdsong`. Heron compares adjacent 30-minute windows once a minute. Use `--alert-window` to change the length of each window.

An alert opens after two consecutive comparisons where each window has at least five completed turns and the recent p95 is at least 50% and one second higher than the baseline. The next comparison with enough turns below that threshold records recovery. A window with too few turns leaves an open alert active. Heron stores the opening comparison, including its trace IDs and host metrics, in ClickHouse.

Run `heron alerts` to list episodes and their status. In another terminal, run `heron web` and open [the local alert dashboard](http://127.0.0.1:8080). Click an alert to see its saved comparison, then follow a trace link to inspect spans and related logs. The dashboard serves read-only pages on loopback and uses the same ClickHouse settings as the CLI.

Alert snapshots have their own history. Trace links work while the source telemetry is still retained.

## Storage

Each OTLP export is converted to one Arrow batch and inserted with `async_insert`, so ClickHouse groups small exports from many machines into larger parts. Heron answers the sender only after ClickHouse has written the rows. If ClickHouse is down or overloaded, ingest returns HTTP 503 or gRPC `UNAVAILABLE` and the Collector retries.

Each signal has a MergeTree table partitioned by day. `metrics` is sorted by host, metric, attributes, and time. `spans` is sorted by service, operation, and time. `logs` is sorted by service and time. `spans` and `logs` have a bloom filter on `trace_id`, so opening one trace skips most of the data. Rows older than 7 days are dropped a day at a time. Change that per table with:

```sql
ALTER TABLE heron.metrics MODIFY TTL toDateTime(ts) + INTERVAL 30 DAY
```

Idle memory of `heron serve` itself should stay under 50 MB. ClickHouse runs as its own process.

Release tags `v*` publish binaries for Apple Silicon, Linux x86-64, and Linux ARM64.
