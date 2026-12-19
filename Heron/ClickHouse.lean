import Heron.Flatten

namespace Heron.ClickHouse

/-- ClickHouse HTTP endpoint, from `HERON_CLICKHOUSE_URL` or the local default. -/
def baseUrl : IO String :=
  return (← IO.getEnv "HERON_CLICKHOUSE_URL").getD "http://127.0.0.1:8123"

def database : IO String :=
  return (← IO.getEnv "HERON_CLICKHOUSE_DB").getD "heron"

/-- Run a statement or query through the ClickHouse HTTP API via `curl`.
    The query is the request body; insert data, when present, follows it. -/
def request (query : String) (body : Option String := none) : IO String := do
  let url ← baseUrl
  let db ← database
  let payload := match body with
    | some data => query ++ "\n" ++ data
    | none => query
  let args := #["-sS", "--fail-with-body", "-X", "POST",
    s!"{url}/?database={db}&async_insert=1&wait_for_async_insert=1",
    "--data-binary", payload]
  let out ← IO.Process.output { cmd := "curl", args }
  if out.exitCode != 0 then
    throw (IO.userError s!"ClickHouse request failed: {out.stderr.trim} {out.stdout.trim}")
  return out.stdout

def exec (sql : String) : IO Unit := do
  let _ ← request sql
  return ()

def query (sql : String) : IO String := request sql

def spansSchema : String :=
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
  "TTL toDateTime(ts) + INTERVAL 7 DAY SETTINGS ttl_only_drop_parts = 1"

def migrate : IO Unit := do
  let db ← database
  -- Database creation cannot run inside the database itself.
  let url ← baseUrl
  let out ← IO.Process.output { cmd := "curl", args :=
    #["-sS", "--fail-with-body", "-X", "POST", s!"{url}/", "--data-binary",
      s!"CREATE DATABASE IF NOT EXISTS {db}"] }
  if out.exitCode != 0 then
    throw (IO.userError s!"ClickHouse migrate failed: {out.stderr.trim} {out.stdout.trim}")
  exec spansSchema

def insertSpans (spans : Array Heron.Flatten.StoredSpan) : IO Unit := do
  if spans.isEmpty then return
  let body := String.intercalate "\n" (spans.toList.map Heron.Flatten.toJsonRow)
  let _ ← request "INSERT INTO spans FORMAT JSONEachRow" (some body)
  return ()

end Heron.ClickHouse
