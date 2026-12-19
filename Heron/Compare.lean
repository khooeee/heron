import Lean.Data.Json
import Heron.Json

namespace Heron.Compare

open Lean

/-- Root span predicate identifying one completed agent turn. -/
def agentTurnRoot : String :=
  "parent_span_id = '' AND (attrs['gen_ai.operation.name'] = 'invoke_agent' " ++
    "OR name = 'invoke_agent' OR startsWith(name, 'invoke_agent '))"

/-- Furthest back any tool looks, matching the Rust server. -/
def maxLookbackNs : Nat := 7 * 24 * 60 * 60 * 1_000_000_000

/-! ### SQL, ported from `crates/store/src/comparison.rs` and `comparison/hosts.rs` -/

/-- One agent root per trace; every span is assigned to the window where the turn ended. -/
def completedTurnsCte : String :=
  "WITH fromUnixTimestamp64Nano({scan_start_ns:Int64}, 'UTC') AS scan_start, " ++
    "fromUnixTimestamp64Nano({recent_end_ns:Int64}, 'UTC') AS recent_end, " ++
    "completed_turns AS (" ++
    "SELECT trace_id, " ++
    "argMin(toUnixTimestamp64Nano(ts) + duration_ns, (ts, span_id)) AS completed_ns, " ++
    "argMin(duration_ns, (ts, span_id)) AS turn_duration_ns, " ++
    "argMin(host, (ts, span_id)) AS turn_host " ++
    "FROM spans " ++
    "WHERE service = {service:String} AND ts >= scan_start AND ts < recent_end " ++
    "AND " ++ agentTurnRoot ++ " " ++
    "GROUP BY trace_id " ++
    "HAVING completed_ns >= {baseline_start_ns:Int64} " ++
    "AND completed_ns < {recent_end_ns:Int64})"

def windowStatsSql : String :=
  "SELECT completed_ns >= {split_ns:Int64} AS is_recent, " ++
    "count() AS turns, " ++
    "countIf(turn_host IN ('', 'unknown')) AS unattributed_turns, " ++
    "countIf(trace_id IN (SELECT trace_id FROM spans WHERE status = 'error' " ++
    "AND ts >= scan_start AND ts < recent_end " ++
    "AND trace_id IN (SELECT trace_id FROM completed_turns))) AS failed_turns, " ++
    "failed_turns / turns AS error_rate, " ++
    "toInt64(quantileTDigest(0.95)(turn_duration_ns)) AS p95_duration_ns, " ++
    "argMax(trace_id, (turn_duration_ns, trace_id)) AS slowest_trace_id " ++
    "FROM completed_turns GROUP BY is_recent FORMAT JSONEachRow"

/-- One tool observation per span ID, even when a sender retried an accepted export. -/
def toolSlowdownsSql : String :=
  "SELECT tool, " ++
    "countIf(NOT is_recent) AS baseline_calls, " ++
    "countIf(is_recent) AS recent_calls, " ++
    "toInt64(quantileTDigestOrNullIf(0.95)(call_duration_ns, NOT is_recent)) AS baseline_p95_ns, " ++
    "toInt64(quantileTDigestOrNullIf(0.95)(call_duration_ns, is_recent)) AS recent_p95_ns, " ++
    "recent_p95_ns - baseline_p95_ns AS p95_increase_ns, " ++
    "argMaxIf(trace_id, (call_duration_ns, trace_id), is_recent) AS slowest_recent_trace_id " ++
    "FROM (" ++
    "SELECT calls.trace_id AS trace_id, " ++
    "argMin(if(attrs['gen_ai.tool.name'] != '', attrs['gen_ai.tool.name'], " ++
    "if(startsWith(name, 'execute_tool '), " ++
    "substring(name, length('execute_tool ') + 1), name)), ts) AS tool, " ++
    "max(duration_ns) AS call_duration_ns, " ++
    "any(completed_ns) >= {split_ns:Int64} AS is_recent " ++
    "FROM spans AS calls " ++
    "INNER JOIN completed_turns AS turns ON calls.trace_id = turns.trace_id " ++
    "WHERE ts >= scan_start AND ts < recent_end " ++
    "AND (attrs['gen_ai.operation.name'] = 'execute_tool' " ++
    "OR name = 'execute_tool' OR startsWith(name, 'execute_tool ')) " ++
    "GROUP BY calls.trace_id, span_id" ++
    ") " ++
    "GROUP BY tool " ++
    "HAVING p95_increase_ns > 0 " ++
    "ORDER BY p95_increase_ns DESC, tool " ++
    "LIMIT 10 FORMAT JSONEachRow"

def hostTurnsSql : String :=
  "SELECT turn_host AS host, " ++
    "countIf(completed_ns < {split_ns:Int64}) AS baseline_turns, " ++
    "toInt64(quantileTDigestOrNullIf(0.95)(turn_duration_ns, completed_ns < {split_ns:Int64})) AS baseline_p95_ns, " ++
    "countIf(completed_ns >= {split_ns:Int64}) AS recent_turns, " ++
    "toInt64(quantileTDigestOrNullIf(0.95)(turn_duration_ns, completed_ns >= {split_ns:Int64})) AS recent_p95_ns " ++
    "FROM completed_turns " ++
    "WHERE turn_host NOT IN ('', 'unknown') " ++
    "GROUP BY host " ++
    "ORDER BY count() DESC, host " ++
    "LIMIT 11 FORMAT JSONEachRow"

/-- Average CPU cores per timestamp after coalescing repeats of each time series.
    The gap includes the start and end of the window as well as gaps between samples. -/
def metricsSql : String :=
  "WITH fromUnixTimestamp64Nano({baseline_start_ns:Int64}, 'UTC') AS window_start, " ++
    "fromUnixTimestamp64Nano({recent_end_ns:Int64}, 'UTC') AS window_end, " ++
    "readings AS (" ++
    "SELECT host, metric, ts, attrs, avg(value) AS series_value " ++
    "FROM metrics " ++
    "WHERE host IN (SELECT arrayJoin(JSONExtract({hosts:String}, 'Array(String)'))) " ++
    "AND ts >= window_start AND ts < window_end " ++
    "AND (" ++
    "(metric = 'system.cpu.utilization' AND unit = '1' AND value BETWEEN 0 AND 1 " ++
    "AND (attrs['state'] = 'idle' OR attrs['cpu.mode'] = 'idle')) " ++
    "OR " ++
    "(metric = 'system.memory.usage' AND unit = 'By' AND isFinite(value) AND value >= 0 " ++
    "AND (attrs['state'] = 'used' OR attrs['system.memory.state'] = 'used'))" ++
    ") " ++
    "GROUP BY host, metric, ts, attrs), " ++
    "samples_per_ts AS (" ++
    "SELECT host, metric, toUnixTimestamp64Nano(ts) AS ts_ns, " ++
    "ts_ns >= {split_ns:Int64} AS is_recent, " ++
    "if(metric = 'system.cpu.utilization', 1 - avg(series_value), avg(series_value)) AS reading " ++
    "FROM readings " ++
    "GROUP BY host, metric, ts), " ++
    "samples_with_gaps AS (" ++
    "SELECT *, lagInFrame(ts_ns, 1, toInt64(0)) OVER (" ++
    "PARTITION BY host, metric, is_recent ORDER BY ts_ns " ++
    "ROWS BETWEEN 1 PRECEDING AND CURRENT ROW" ++
    ") AS previous_ns " ++
    "FROM samples_per_ts) " ++
    "SELECT host, metric = 'system.cpu.utilization' AS is_cpu, is_recent, " ++
    "count() AS samples, avg(reading) AS average, max(reading) AS peak, " ++
    "min(ts_ns) AS first_sample_ns, max(ts_ns) AS last_sample_ns, " ++
    "greatest( " ++
    "max(ts_ns - greatest(previous_ns, if(is_recent, {split_ns:Int64}, {baseline_start_ns:Int64}))), " ++
    "if(is_recent, {recent_end_ns:Int64}, {split_ns:Int64}) - last_sample_ns " ++
    ") AS max_gap_ns " ++
    "FROM samples_with_gaps " ++
    "GROUP BY host, metric, is_recent " ++
    "FORMAT JSONEachRow"

/-! ### Assembly -/

/-- Stats fields as the Rust `WindowStats` serializes them (`is_recent` is skipped). -/
def statsFields : List String :=
  ["turns", "unattributed_turns", "failed_turns", "error_rate",
   "p95_duration_ns", "slowest_trace_id"]

/-- Window stats from a query row, or the serde defaults when the window had no turns. -/
def statsJsonOr (row? : Option Json) : Json :=
  match row? with
  | some row => Json.mkObj (statsFields.map fun k => (k, Heron.Json.fieldD row k))
  | none => Json.mkObj [
      ("turns", 0), ("unattributed_turns", 0), ("failed_turns", 0),
      ("error_rate", Json.null), ("p95_duration_ns", Json.null),
      ("slowest_trace_id", Json.null)]

/-- A `Window`: window bounds flattened together with its stats. -/
def windowJson (startNs endNs : Nat) (stats : Json) : Json :=
  Json.mergeObj stats (Json.mkObj [("start_ns", startNs), ("end_ns", endNs)])

/-- `Samples::empty`: no readings, with the gap spanning the whole window. -/
def emptySamples (windowNs : Nat) : Json :=
  Json.mkObj [("samples", 0), ("average", Json.null), ("peak", Json.null),
    ("first_sample_ns", Json.null), ("last_sample_ns", Json.null),
    ("max_gap_ns", windowNs)]

def hostWindowJson (turns p95 : Json) (windowNs : Nat) : Json :=
  Json.mkObj [("turns", turns), ("p95_duration_ns", p95),
    ("cpu_busy", emptySamples windowNs),
    ("memory_used_bytes", emptySamples windowNs)]

def hostNameOf (host : Json) : String :=
  match Heron.Json.fieldD host "host" with
  | Json.str s => s
  | _ => ""

/-- The `samples`, `average`, `peak`, `first_sample_ns`, `last_sample_ns`, `max_gap_ns`
    fields of a metrics row, in `Samples` shape. -/
def samplesJson (row : Json) : Json :=
  Json.mkObj [("samples", Heron.Json.fieldD row "samples"),
    ("average", Heron.Json.fieldD row "average"),
    ("peak", Heron.Json.fieldD row "peak"),
    ("first_sample_ns", Heron.Json.fieldD row "first_sample_ns"),
    ("last_sample_ns", Heron.Json.fieldD row "last_sample_ns"),
    ("max_gap_ns", Heron.Json.fieldD row "max_gap_ns")]

/-- Host turn counts plus per-window CPU and memory samples, capped at ten hosts. -/
def hostContext (params : List (String × String)) (baselineNs recentNs : Nat) : IO Json := do
  let rows ← Heron.Json.queryRows (completedTurnsCte ++ hostTurnsSql) params
  let hosts_truncated := rows.size > 10
  let turnRows := List.toArray (rows.toList.take 10)
  if turnRows.isEmpty then
    return Json.mkObj [("hosts", Json.arr #[]), ("hosts_truncated", Json.bool false)]
  let mut hosts := turnRows.map fun row =>
    Json.mkObj [("host", Heron.Json.fieldD row "host"),
      ("baseline", hostWindowJson (Heron.Json.fieldD row "baseline_turns")
        (Heron.Json.fieldD row "baseline_p95_ns") baselineNs),
      ("recent", hostWindowJson (Heron.Json.fieldD row "recent_turns")
        (Heron.Json.fieldD row "recent_p95_ns") recentNs)]
  let hostNames := Json.compress (Json.arr (turnRows.map fun r => Heron.Json.fieldD r "host"))
  let metricRows ← Heron.Json.queryRows metricsSql (params ++ [("hosts", hostNames)])
  for row in metricRows do
    let host := match Heron.Json.fieldD row "host" with
      | Json.str s => s
      | _ => ""
    match hosts.findIdx? (fun h => hostNameOf h == host) with
    | some i =>
        let winKey := if Heron.Json.jsonNat? (Heron.Json.fieldD row "is_recent") == some 1
          then "recent" else "baseline"
        let kindKey := if Heron.Json.jsonNat? (Heron.Json.fieldD row "is_cpu") == some 1
          then "cpu_busy" else "memory_used_bytes"
        let h := hosts[i]!
        let win := Json.setObjVal! (Heron.Json.fieldD h winKey) kindKey (samplesJson row)
        hosts := hosts.set! i (Json.setObjVal! h winKey win)
    | none => pure ()
  return Json.mkObj [("hosts", Json.arr hosts), ("hosts_truncated", Json.bool hosts_truncated)]

/-! ### compare_windows -/

/-- Window boundaries in nanoseconds, anchored at ClickHouse's clock the way the Rust
    server anchors at `SystemTime::now`. -/
def boundaries (windowNs endAgoNs : Nat) : IO (Except String (Nat × Nat × Nat × Nat)) := do
  let rows ← Heron.Json.queryRows "SELECT toUnixTimestamp64Nano(now64(9)) AS now_ns FORMAT JSONEachRow"
  match rows[0]? with
  | some row =>
      match Heron.Json.jsonNat? (Heron.Json.fieldD row "now_ns") with
      | some now =>
          let recentEnd := now - endAgoNs
          let split := recentEnd - windowNs
          pure (.ok (now - maxLookbackNs, split - windowNs, split, recentEnd))
      | none => pure (.error "could not read the ClickHouse clock")
  | none => pure (.error "could not read the ClickHouse clock")

/-- Compare two adjacent, equal-length windows of completed agent turns for one service. -/
def compareWindows (args : Json) : IO (Except String Json) := do
  let service := Heron.Json.optStr args "service" |>.getD ""
  if service.toList.all (·.isWhitespace) then
    return .error "Service must be non-empty."
  let window ← match Heron.Json.durationNsArg args "window" (some "30m") with
    | .ok ns => pure ns
    | .error e => return .error e
  let endAgo ← match Heron.Json.durationNsArg args "end_ago" none with
    | .ok ns => pure ns
    | .error e => return .error e
  if window * 2 + endAgo > maxLookbackNs then
    return .error "Both windows must fit within the last 7 days."
  let bounds ← boundaries window endAgo
  let (scanStart, baselineStart, split, recentEnd) ← match bounds with
    | .ok b => pure b
    | .error e => return .error e
  let params := [("service", service),
    ("scan_start_ns", toString scanStart), ("baseline_start_ns", toString baselineStart),
    ("split_ns", toString split), ("recent_end_ns", toString recentEnd)]
  let statsRows ← Heron.Json.queryRows (completedTurnsCte ++ windowStatsSql) params
  let statsRow? (isRecent : Nat) : Option Json :=
    statsRows.find? fun r => Heron.Json.jsonNat? (Heron.Json.fieldD r "is_recent") == some isRecent
  let baselineStats := statsJsonOr (statsRow? 0)
  let recentStats := statsJsonOr (statsRow? 1)
  let turnsB := Heron.Json.jsonNat? (Heron.Json.fieldD baselineStats "turns") |>.getD 0
  let turnsR := Heron.Json.jsonNat? (Heron.Json.fieldD recentStats "turns") |>.getD 0
  let unattributedB := Heron.Json.jsonNat? (Heron.Json.fieldD baselineStats "unattributed_turns") |>.getD 0
  let unattributedR := Heron.Json.jsonNat? (Heron.Json.fieldD recentStats "unattributed_turns") |>.getD 0
  let toolSlowdowns ←
    if turnsB > 0 && turnsR > 0 then
      Heron.Json.queryRows (completedTurnsCte ++ toolSlowdownsSql) params
    else
      pure #[]
  let hosts ←
    if turnsB > unattributedB || turnsR > unattributedR then
      hostContext params (split - baselineStart) (recentEnd - split)
    else
      pure (Json.mkObj [("hosts", Json.arr #[]), ("hosts_truncated", Json.bool false)])
  return .ok (Json.mkObj [
    ("service", service),
    ("baseline", windowJson baselineStart split baselineStats),
    ("recent", windowJson split recentEnd recentStats),
    ("tool_slowdowns", Json.arr toolSlowdowns),
    ("hosts", Heron.Json.fieldD hosts "hosts"),
    ("hosts_truncated", Heron.Json.fieldD hosts "hosts_truncated")])

end Heron.Compare
