# Heron

One Rust server binary. It receives OpenTelemetry host metrics, stores them in Parquet, and shows CPU and memory history by machine.

## Code map

- `crates/otlp`: OTLP metrics export to one Arrow batch. Gauges and sums are kept. Histograms and summaries are skipped.
- `crates/store`: write-ahead log, hourly Parquet files, retention, and DataFusion history.
- `crates/serve`: HTTP `:4318` and gRPC `:4317`, bearer token, and TLS when the bind address is not loopback.
- `crates/heron`: `heron serve`, `heron history`, and `heron query`.
- `examples/collector-hostmetrics.yaml`: Collector config that scrapes a machine and sends it here.

`ts` is Unix time in nanoseconds. Repeated strings are dictionary-encoded in Parquet. Writes are acknowledged after the WAL is fsynced. Hour files are replaced only after the manifest is fsynced.

## Checks

```sh
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
