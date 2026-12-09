# Heron

One Rust server binary. It receives OpenTelemetry host metrics, stores them in ClickHouse, and shows CPU and memory history by machine.

## Code map

- `crates/otlp`: OTLP metrics export to one Arrow batch. Gauges and sums are kept. Histograms and summaries are skipped.
- `crates/store`: ClickHouse over HTTP. Table schema, Arrow inserts, history, and read-only SQL.
- `crates/serve`: HTTP `:4318` and gRPC `:4317`, bearer token, and TLS when the bind address is not loopback.
- `crates/heron`: `heron serve`, `heron history`, and `heron query`, plus the `--clickhouse-*` flags.
- `examples/collector-hostmetrics.yaml`: Collector config that scrapes a machine and sends it here.

`ts` leaves the decoder as Unix nanoseconds in an `Int64` and is sent to ClickHouse as an Arrow UTC timestamp, stored as `DateTime64(9, 'UTC')`. Writes are acknowledged after ClickHouse confirms the insert (`async_insert` with `wait_for_async_insert`). Retention is the table's TTL.

## Checks

```sh
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && HERON_TEST_CLICKHOUSE_URL=http://localhost:8123 cargo test --workspace
```

Tests that need ClickHouse skip when `HERON_TEST_CLICKHOUSE_URL` is unset. Each creates its own `heron_*test_*` database and drops it. CI runs them against a ClickHouse service container.
