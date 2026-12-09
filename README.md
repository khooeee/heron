# heron

A Rust server for macOS and Linux. It receives CPU and memory metrics over OpenTelemetry, stores them in ClickHouse, and shows each machine's history from the terminal.

Apps and the OpenTelemetry Collector send OTLP. Heron does not install an agent of its own. v0 stores gauges and sums. Traces, logs, and a web UI come later.

## Run it

Heron needs a ClickHouse server. On a Mac:

```sh
brew install --cask clickhouse
mkdir -p ~/clickhouse && cd ~/clickhouse && clickhouse server
```

Then start Heron. It creates the `heron` database and `metrics` table if they are missing.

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

`heron query` runs one read-only ClickHouse statement. `clickhouse client --database heron` works too.

`system.memory.usage` is bytes. `system.cpu.utilization` is a fraction. `system.cpu.time` is a cumulative sum, shown as the collector sent it.

## Storage

Each OTLP export is converted to one Arrow batch and inserted with `async_insert`, so ClickHouse groups small exports from many machines into larger parts. Heron answers the sender only after ClickHouse has written the rows. If ClickHouse is down or overloaded, ingest returns HTTP 503 or gRPC `UNAVAILABLE` and the Collector retries.

`metrics` is a MergeTree table sorted by host, metric, attributes, and time, and partitioned by day. Rows older than 7 days are dropped a day at a time. Change that with:

```sql
ALTER TABLE heron.metrics MODIFY TTL toDateTime(ts) + INTERVAL 30 DAY
```

Idle memory of `heron serve` itself should stay under 50 MB. ClickHouse runs as its own process.

Release tags `v*` publish binaries for Apple Silicon, Linux x86-64, and Linux ARM64.
