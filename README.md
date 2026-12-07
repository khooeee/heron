# heron

A single Rust binary for macOS and Linux. It receives CPU and memory metrics over OpenTelemetry, stores them on disk, and shows each machine's history from the terminal.

Apps and the OpenTelemetry Collector send OTLP. Heron does not install an agent of its own. v0 stores gauges and sums. Traces, logs, and a web UI come later.

## Run it

```sh
cargo run --release -p heron -- serve --data ./heron-data
```

HTTP listens on `127.0.0.1:4318` and gRPC on `127.0.0.1:4317`. Loopback does not require a token. Any other bind address requires `HERON_TOKEN` (or `--token`) and `--tls-cert` / `--tls-key`.

```sh
HERON_TOKEN=replace-me cargo run --release -p heron -- serve \
  --data ./heron-data \
  --listen 0.0.0.0 \
  --tls-cert cert.pem \
  --tls-key key.pem
```

Put the Collector config in `examples/collector-hostmetrics.yaml` on each Mac or Linux machine. Set `host.name` so two machines stay separate. Then:

```sh
heron history --data ./heron-data --since 1h
heron query --data ./heron-data --sql "SELECT host, metric, value FROM metrics ORDER BY ts DESC LIMIT 20"
```

`system.memory.usage` is bytes. `system.cpu.utilization` is a fraction. `system.cpu.time` is a cumulative sum, shown as the collector sent it.

History survives `kill -9`. The process acks a write after it is fsynced to the write-ahead log, then folds that log into hourly Zstandard Parquet files. Files older than `--retain` (default `7d`) are deleted. A second `heron serve` on the same data directory exits instead of sharing the lock.

Idle memory of `heron serve` should stay under 50 MB. Unflushed data is capped by `--buffer-mb` (default 32). When the cap is hit, ingest returns HTTP 429 or gRPC `RESOURCE_EXHAUSTED` so the sender retries.

Release tags `v*` publish binaries for Apple Silicon, Linux x86-64, and Linux ARM64.
