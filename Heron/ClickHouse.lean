import Heron.Flatten
import Heron.Signals

namespace Heron.ClickHouse

/-- ClickHouse HTTP endpoint, from `HERON_CLICKHOUSE_URL` or the local default. -/
def baseUrl : IO String :=
  return (← IO.getEnv "HERON_CLICKHOUSE_URL").getD "http://127.0.0.1:8123"

def database : IO String :=
  return (← IO.getEnv "HERON_CLICKHOUSE_DB").getD "heron"

def hexChar (n : Nat) : Char := "0123456789ABCDEF".toList[n]!

/-- Percent-encode a string for use in a URL query. -/
def urlEncode (s : String) : String :=
  String.ofList (s.toUTF8.data.toList.flatMap fun b =>
    let n := b.toNat
    if ('0' ≤ Char.ofNat n && Char.ofNat n ≤ '9')
        || ('A' ≤ Char.ofNat n && Char.ofNat n ≤ 'Z')
        || ('a' ≤ Char.ofNat n && Char.ofNat n ≤ 'z')
        || n == 45 || n == 95 || n == 46 || n == 126 then
      [Char.ofNat n]
    else ['%', hexChar (n / 16), hexChar (n % 16)])

/-- Run a statement or query through the ClickHouse HTTP API via `curl`.
    The query is the request body; insert data, when present, follows it.
    `params` become `param_<name>` URL parameters usable as `{name:Type}` in the SQL. -/
def request (query : String) (body : Option String := none)
    (params : List (String × String) := []) : IO String := do
  let url ← baseUrl
  let db ← database
  let paramStr := String.intercalate "&" (params.map fun (k, v) =>
    s!"param_{urlEncode k}={urlEncode v}")
  let payload := match body with
    | some data => query ++ "\n" ++ data
    | none => query
  let args := #["-sS", "--fail-with-body", "-X", "POST",
    s!"{url}/?database={db}&async_insert=1&wait_for_async_insert=1" ++
      (if paramStr.isEmpty then "" else "&" ++ paramStr),
    "--data-binary", "@-"]
  -- The payload goes through stdin: the OS caps command-line arguments well below
  -- the 8 MiB an export may be (1 MiB in total on macOS, 128 KiB each on Linux).
  let out ← IO.Process.output { cmd := "curl", args } (some payload)
  if out.exitCode != 0 then
    throw (IO.userError s!"ClickHouse request failed: {out.stderr.trimAscii} {out.stdout.trimAscii}")
  return out.stdout

def exec (sql : String) : IO Unit := do
  let _ ← request sql
  return ()

def query (sql : String) (params : List (String × String) := []) : IO String :=
  request sql none params

/-- TTL clause shared by all telemetry tables: keep `secs` seconds of data. -/
def ttlClause (secs : Nat) : String :=
  s!"TTL toDateTime(ts) + INTERVAL {secs} SECOND SETTINGS ttl_only_drop_parts = 1"

def spansSchema (secs : Nat) : String :=
  "CREATE TABLE IF NOT EXISTS spans (" ++
  "ts DateTime64(9, 'UTC') CODEC(Delta, ZSTD), " ++
  "trace_id String CODEC(ZSTD), span_id String CODEC(ZSTD), parent_span_id String CODEC(ZSTD), " ++
  "service LowCardinality(String), host LowCardinality(String), name LowCardinality(String), " ++
  "kind LowCardinality(String), duration_ns Int64 CODEC(T64, ZSTD), " ++
  "status LowCardinality(String), status_message String CODEC(ZSTD), " ++
  "attrs Map(LowCardinality(String), String) CODEC(ZSTD), " ++
  "resource Map(LowCardinality(String), String) CODEC(ZSTD), " ++
  "INDEX trace_id_bloom trace_id TYPE bloom_filter(0.001) GRANULARITY 1) " ++
  "ENGINE = MergeTree PARTITION BY toDate(ts) ORDER BY (service, name, ts) " ++
  ttlClause secs

def metricsSchema (secs : Nat) : String :=
  "CREATE TABLE IF NOT EXISTS metrics (" ++
  "ts DateTime64(9, 'UTC') CODEC(DoubleDelta, ZSTD), " ++
  "host LowCardinality(String), service LowCardinality(String), " ++
  "metric LowCardinality(String), kind LowCardinality(String), unit LowCardinality(String), " ++
  "attrs Map(LowCardinality(String), String) CODEC(ZSTD), value Float64 CODEC(Gorilla, ZSTD)) " ++
  "ENGINE = MergeTree PARTITION BY toDate(ts) ORDER BY (host, metric, ts) " ++
  ttlClause secs

def logsSchema (secs : Nat) : String :=
  "CREATE TABLE IF NOT EXISTS logs (" ++
  "ts DateTime64(9, 'UTC') CODEC(Delta, ZSTD), service LowCardinality(String), " ++
  "host LowCardinality(String), severity LowCardinality(String), severity_number UInt8, " ++
  "body String CODEC(ZSTD), trace_id String CODEC(ZSTD), span_id String CODEC(ZSTD), " ++
  "attrs Map(LowCardinality(String), String) CODEC(ZSTD), " ++
  "resource Map(LowCardinality(String), String) CODEC(ZSTD), " ++
  "INDEX trace_id_bloom trace_id TYPE bloom_filter(0.001) GRANULARITY 1) " ++
  "ENGINE = MergeTree PARTITION BY toDate(ts) ORDER BY (service, ts) " ++
  ttlClause secs

/-- Create the database and tables if missing, then apply `retentionSecs` as the
    TTL even on tables that already existed with a different retention. -/
def migrate (retentionSecs : Nat) : IO Unit := do
  let db ← database
  -- Database creation cannot run inside the database itself.
  let url ← baseUrl
  let out ← IO.Process.output { cmd := "curl", args :=
    #["-sS", "--fail-with-body", "-X", "POST", s!"{url}/", "--data-binary",
      s!"CREATE DATABASE IF NOT EXISTS {db}"] }
  if out.exitCode != 0 then
    throw (IO.userError s!"ClickHouse migrate failed: {out.stderr.trimAscii} {out.stdout.trimAscii}")
  exec (spansSchema retentionSecs)
  exec (metricsSchema retentionSecs)
  exec (logsSchema retentionSecs)
  for table in ["spans", "metrics", "logs"] do
    exec s!"ALTER TABLE {table} MODIFY TTL toDateTime(ts) + INTERVAL {retentionSecs} SECOND"

def insertSpans (spans : Array Heron.Flatten.StoredSpan) : IO Unit := do
  if spans.isEmpty then return
  let body := String.intercalate "\n" (spans.toList.map Heron.Flatten.toJsonRow)
  let _ ← request "INSERT INTO spans FORMAT JSONEachRow" (some body)
  return ()

def insertMetrics (rows : Array Heron.Signals.StoredMetric) : IO Unit := do
  if rows.isEmpty then return
  let body := String.intercalate "\n" (rows.toList.map Heron.Signals.metricToJsonRow)
  let _ ← request "INSERT INTO metrics FORMAT JSONEachRow" (some body)
  return ()

def insertLogs (rows : Array Heron.Signals.StoredLog) : IO Unit := do
  if rows.isEmpty then return
  let body := String.intercalate "\n" (rows.toList.map Heron.Signals.logToJsonRow)
  let _ ← request "INSERT INTO logs FORMAT JSONEachRow" (some body)
  return ()

end Heron.ClickHouse
