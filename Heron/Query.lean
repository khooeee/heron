import Heron.ClickHouse
import Heron.Duration
import Heron.Flatten

namespace Heron.Query

/-- Parsed CLI flags: `--name value`, `--name=value`, bare `--flag`, and positionals. -/
structure Opts where
  values : List (String × String) := []
  flags : List String := []
  positional : List String := []
  deriving Inhabited

def parseArgs (bools : List String) (args : List String) : Except String Opts := do
  let rec go (o : Opts) (rest : List String) : Except String Opts :=
    match rest with
    | [] => pure o
    | a :: more =>
      if a.startsWith "--" then
        let name := (a.drop 2).toString
        let parts := name.splitOn "="
        if parts.length ≥ 2 then
          go { o with values := o.values ++ [(parts[0]!, String.intercalate "=" (parts.drop 1))] } more
        else if name ∈ bools then
          go { o with flags := o.flags ++ [name] } more
        else
          match more with
          | v :: rest => go { o with values := o.values ++ [(name, v)] } rest
          | [] => throw s!"missing value for --{name}"
      else
        go { o with positional := o.positional ++ [a] } more
  go {} args

def opt (o : Opts) (k : String) : Option String :=
  (o.values.find? (·.1 == k)).map (·.2)

def flag (o : Opts) (k : String) : Bool := k ∈ o.flags

def limitParam (o : Opts) (fallback : Nat) : String :=
  match opt o "limit" with
  | some s => toString (s.toNat?.getD fallback)
  | none => toString fallback

def fields (line : String) : List String := line.splitOn "\t"

def strAt (f : List String) (i : Nat) : String := f[i]?.getD ""

def natAt (f : List String) (i : Nat) : Nat :=
  match f[i]? with
  | some s => s.toNat?.getD 0
  | none => 0

def intAt (f : List String) (i : Nat) : Int :=
  match f[i]? with
  | some s => s.toInt?.getD 0
  | none => 0

/-- `--since` as a nanosecond count for `toIntervalNanosecond`, defaulting to `fallback`. -/
def sinceNs (o : Opts) (fallback : String) : Except String String := do
  match opt o "since" with
  | none =>
      match Heron.Duration.parse fallback with
      | some ns => pure (toString ns)
      | none => throw s!"bad default duration {fallback}"
  | some d =>
      match Heron.Duration.parse d with
      | some ns => pure (toString ns)
      | none => throw s!"bad --since {d} (use 500ms, 90s, 15m, 1h, 7d)"

/-- `--min-duration` as nanoseconds, empty when absent. -/
def durationNs (o : Opts) (name : String) : Except String String := do
  match opt o name with
  | none => pure "0"
  | some d =>
      match Heron.Duration.parse d with
      | some ns => pure (toString ns)
      | none => throw s!"bad --{name} {d} (use 250ms, 2s, 15m)"

/-- Lowest `severity_number` for `--severity`: a name or a number. -/
def severityMin (o : Opts) : Except String String := do
  match opt o "severity" with
  | none => pure "0"
  | some s =>
      match s.toNat? with
      | some n => pure (toString n)
      | none =>
        let n := match s with
          | "trace" => some 1 | "debug" => some 5 | "info" => some 9
          | "warn" => some 13 | "error" => some 17 | "fatal" => some 21
          | _ => none
        match n with
        | some v => pure (toString v)
        | none => throw s!"bad --severity {s} (trace, debug, info, warn, error, fatal)"

/-- Run a TabSeparated query, printing `(no rows)` when empty. -/
def run (sql : String) (params : List (String × String)) : IO Unit := do
  let out ← Heron.ClickHouse.query sql params
  if out.trimAscii.isEmpty then IO.println "(no rows)" else IO.print out

/-- `MM-DD HH:MM:SS.mmm` clock from a nanosecond string, like the Rust CLI's `clock`. -/
def clock (ns : String) : String :=
  match ns.toNat? with
  | some n =>
      let s := Heron.Flatten.formatTs (UInt64.ofNat n)
      ((s.drop 5).take 14).toString ++ "." ++ ((s.drop 20).take 3).toString
  | none => ns

def clip (s : String) (w : Nat) : String :=
  if s.length ≤ w then s else ((s.take (w - 1)).toString) ++ "…"

def padL (s : String) (w : Nat) : String :=
  String.ofList (List.replicate (w - min w s.length) ' ') ++ s

def padR (s : String) (w : Nat) : String :=
  s ++ String.ofList (List.replicate (w - min w s.length) ' ')


def traces (args : List String) : IO Unit := do
  let o ← match parseArgs ["errors"] args with
    | .ok o => pure o
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  let since ← match sinceNs o "1h" with
    | .ok v => pure v
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  let minDur ← match durationNs o "min-duration" with
    | .ok v => pure v
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  let sql := "SELECT trace_id, start_ns, trace_duration_ns, root_service, root_name, span_count, error_count " ++
    "FROM (SELECT trace_id, " ++
    "toUnixTimestamp64Nano(min(ts)) AS start_ns, " ++
    "max(toUnixTimestamp64Nano(ts) + duration_ns) - start_ns AS trace_duration_ns, " ++
    "if(countIf(parent_span_id = '') > 0, argMinIf(service, ts, parent_span_id = ''), argMin(service, ts)) AS root_service, " ++
    "if(countIf(parent_span_id = '') > 0, argMinIf(name, ts, parent_span_id = ''), argMin(name, ts)) AS root_name, " ++
    "count() AS span_count, countIf(status = 'error') AS error_count " ++
    "FROM spans WHERE ts >= now64(9) - toIntervalNanosecond({since_ns:Int64}) GROUP BY trace_id " ++
    "HAVING ({service:String} = '' OR countIf(service = {service:String}) > 0) " ++
    "AND ({errors_only:UInt8} = 0 OR error_count > 0) " ++
    "AND trace_duration_ns >= {min_duration_ns:Int64}) " ++
    "ORDER BY start_ns DESC, trace_id DESC LIMIT " ++ limitParam o 20 ++ " FORMAT TabSeparated"
  let params := [("since_ns", since), ("service", opt o "service" |>.getD ""),
    ("errors_only", if flag o "errors" then "1" else "0"), ("min_duration_ns", minDur)]
  let out ← Heron.ClickHouse.query sql params
  if out.trimAscii.isEmpty then
    IO.println "no traces"
  else
    IO.println (padR "START (UTC)" 18 ++ "  " ++ padL "DURATION" 9 ++ "  " ++
      padL "SPANS" 5 ++ "  " ++ padL "ERR" 3 ++ "  " ++ padR "SERVICE" 16 ++ "  " ++
      padR "ROOT" 32 ++ "  TRACE ID")
    for line in out.splitOn "\n" do
      let f := fields line
      if f.length ≥ 7 then
        let errsStr := if strAt f 6 == "0" then "" else strAt f 6
        IO.println (padR (clock (strAt f 1)) 18 ++ "  " ++
          padL (Heron.Duration.format (intAt f 2)) 9 ++
          "  " ++ padL (strAt f 5) 5 ++ "  " ++ padL errsStr 3 ++ "  " ++
          padR (clip (strAt f 3) 16) 16 ++ "  " ++
          padR (clip (strAt f 4) 32) 32 ++ "  " ++ (strAt f 0))
      else
        IO.println line
    IO.println ""

def isHex (s : String) : Bool :=
  !s.isEmpty && s.toList.all fun c => c.isDigit || ('a' ≤ c && c ≤ 'f') || ('A' ≤ c && c ≤ 'F')

def showTrace (traceId : String) : IO Unit := do
  if !isHex traceId then
    IO.eprintln "heron: trace id must be hex"
    IO.Process.exit 2
  let rows ← Heron.ClickHouse.query
    "SELECT span_id, parent_span_id, service, name, kind, toUnixTimestamp64Nano(ts) AS start_ns, duration_ns, status, status_message FROM spans WHERE trace_id = {trace:String} ORDER BY ts, span_id LIMIT 10000 FORMAT TabSeparated"
    [("trace", traceId)]
  let logs ← Heron.ClickHouse.query
    "SELECT toUnixTimestamp64Nano(ts) AS ts_ns, service, severity, body, trace_id, span_id FROM logs WHERE trace_id = {trace:String} ORDER BY ts DESC LIMIT 10000 FORMAT TabSeparated"
    [("trace", traceId)]
  if rows.trimAscii.isEmpty && logs.trimAscii.isEmpty then
    IO.println s!"no spans or log lines for trace {traceId}"
  else
    let spanLines := rows.splitOn "\n" |>.filter (!·.isEmpty)
    let spanById (sid : String) : Option String :=
      spanLines.find? fun l => (fields l)[0]? == some sid
    let rec ancestors (sid : String) : Nat → Nat
      | 0 => 0
      | fuel + 1 =>
          match spanById sid with
          | none => 0
          | some l =>
              match (fields l)[1]? with
              | some pid => if pid.isEmpty then 0 else 1 + ancestors pid fuel
              | none => 0
    let depthOf (line : String) : Nat :=
      match (fields line)[1]? with
      | some pid => if pid.isEmpty then 0 else 1 + ancestors pid 1000
      | none => 0
    let minStart := (spanLines.filterMap fun l => (match (fields l)[5]? with | some s => s.toNat? | none => none)).min?.getD 0
    let maxEnd := spanLines.foldl (init := (0 : Int)) fun acc l =>
      let f := fields l
      let s := Int.ofNat (natAt f 5)
      let d := intAt f 6
      max acc (s + max 0 d)
    let failed := spanLines.countP fun l => strAt (fields l) 8 == "error"
    IO.println s!"trace {traceId}  ·  {spanLines.length} spans  ·  {Heron.Duration.format (maxEnd - Int.ofNat minStart)}  ·  {failed} failed"
    IO.println (padL "OFFSET" 10 ++ "  " ++ padL "DURATION" 9 ++ "  " ++
      padR "SERVICE" 16 ++ "  SPAN")
    for line in spanLines do
      let f := fields line
      let start := natAt f 5
      let dur := intAt f 6
      let name := strAt f 3
      let indent := String.ofList (List.replicate (depthOf line * 2) ' ')
      IO.println (padL (Heron.Duration.format (Int.ofNat (start - minStart))) 10 ++ "  " ++
        padL (Heron.Duration.format dur) 9 ++ "  " ++
        padR (clip (strAt f 2) 16) 16 ++ "  " ++ indent ++ name ++
        (if strAt f 8 == "error" then "  ERROR" else ""))
    if !logs.trimAscii.isEmpty then
      IO.println ""
      IO.println "logs:"
      for line in logs.splitOn "\n" do
        if !line.isEmpty then
          let f := fields line
          IO.println (clock (strAt f 0) ++ "  " ++ padR (strAt f 2) 8 ++ "  " ++
            (strAt f 3) ++ (if (strAt f 4).isEmpty then "" else s!"  [{strAt f 4} span {strAt f 5}]"))

def logsCmd (args : List String) : IO Unit := do
  let o ← match parseArgs [] args with
    | .ok o => pure o
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  let since ← match sinceNs o "1h" with
    | .ok v => pure v
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  let sev ← match severityMin o with
    | .ok v => pure v
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  let sql := "SELECT ts, service, severity, body, trace_id, span_id " ++
    "FROM logs WHERE ts >= now64(9) - toIntervalNanosecond({since_ns:Int64}) " ++
    "AND ({service:String} = '' OR service = {service:String}) " ++
    "AND severity_number >= {min_severity:UInt8} " ++
    "AND ({grep:String} = '' OR positionCaseInsensitiveUTF8(body, {grep:String}) > 0) " ++
    "AND ({trace:String} = '' OR trace_id = {trace:String}) " ++
    "ORDER BY ts DESC LIMIT " ++ limitParam o 100 ++ " FORMAT TabSeparated"
  let params := [("since_ns", since), ("service", opt o "service" |>.getD ""),
    ("min_severity", sev), ("grep", opt o "grep" |>.getD ""), ("trace", opt o "trace" |>.getD "")]
  let out ← Heron.ClickHouse.query sql params
  let lines := out.splitOn "\n" |>.filter (!·.isEmpty) |>.reverse
  if lines.isEmpty then IO.println "(no rows)"
  else
    IO.println "ts\tservice\tseverity\tbody\ttrace_id\tspan_id"
    for line in lines do IO.println line

def metricsCmd (args : List String) : IO Unit := do
  let o ← match parseArgs [] args with
    | .ok o => pure o
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  let since ← match sinceNs o "1h" with
    | .ok v => pure v
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  let sql := "SELECT ts, service, metric, kind, value, unit FROM metrics " ++
    "WHERE ts >= now64(9) - toIntervalNanosecond({since_ns:Int64}) " ++
    "AND ({service:String} = '' OR service = {service:String}) " ++
    "AND ({metric:String} = '' OR metric = {metric:String}) " ++
    "AND ({kind:String} = '' OR kind = {kind:String}) " ++
    "ORDER BY ts DESC LIMIT " ++ limitParam o 100 ++ " FORMAT TabSeparated"
  let params := [("since_ns", since), ("service", opt o "service" |>.getD ""),
    ("metric", opt o "metric" |>.getD ""), ("kind", opt o "kind" |>.getD "")]
  let out ← Heron.ClickHouse.query sql params
  if out.trimAscii.isEmpty then IO.println "(no rows)"
  else
    IO.println "ts\tservice\tmetric\tkind\tvalue\tunit"
    IO.print out

def slow (args : List String) : IO Unit := do
  let o ← match parseArgs [] args with
    | .ok o => pure o
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  let since ← match sinceNs o "1h" with
    | .ok v => pure v
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  let sql := "SELECT ts, service, name, kind, duration_ns, status FROM spans " ++
    "WHERE ts >= now64(9) - toIntervalNanosecond({since_ns:Int64}) " ++
    "AND ({service:String} = '' OR service = {service:String}) " ++
    "ORDER BY duration_ns DESC LIMIT " ++ limitParam o 20 ++ " FORMAT TabSeparated"
  let params := [("since_ns", since), ("service", opt o "service" |>.getD "")]
  let out ← Heron.ClickHouse.query sql params
  if out.trimAscii.isEmpty then IO.println "(no rows)"
  else
    IO.println "ts\tservice\tspan\tkind\tduration_ns\tstatus"
    IO.print out

def sqlCmd (args : List String) : IO Unit := do
  let o ← match parseArgs [] args with
    | .ok o => pure o
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  match opt o "sql" with
  | none => IO.eprintln "heron: query needs --sql"; IO.Process.exit 2
  | some sql => run sql []

/-- `--limit` clamped to 1..=10000, like the Rust CLI. -/
def limitClamped (o : Opts) (fallback : Nat) : String :=
  let n := match opt o "limit" with
    | some s => s.toNat?.getD fallback
    | none => fallback
  toString (min 10000 (max 1 n))

/-- `col` rendered with exactly `decimals` fractional digits, like Rust's `{:.N}` formatting.
    ClickHouse has no fixed-precision float format, so scale to an integer and print the digits. -/
def fixedSql (col : String) (decimals : Nat) : String :=
  let scale := 10 ^ decimals
  let i := s!"toInt64(round(abs({col}) * {scale}))"
  let frac := String.intercalate ", " ((List.range decimals).reverse.map fun k =>
    s!"toString(intDiv({i}, {10 ^ k}) % 10)")
  s!"concat(if({col} < 0, '-', ''), toString(intDiv({i}, {scale})), '.', {frac})"

/-- ClickHouse expression rendering `col` as the Rust CLI's `human_bytes`: binary units, one decimal. -/
def humanBytesSql (col : String) : String :=
  let v := s!"abs({col})"
  s!"multiIf({v} >= 1099511627776, concat({fixedSql s!"{v} / 1099511627776" 1}, 'TiB'), " ++
    s!"{v} >= 1073741824, concat({fixedSql s!"{v} / 1073741824" 1}, 'GiB'), " ++
    s!"{v} >= 1048576, concat({fixedSql s!"{v} / 1048576" 1}, 'MiB'), " ++
    s!"{v} >= 1024, concat({fixedSql s!"{v} / 1024" 1}, 'KiB'), " ++
    s!"concat({fixedSql v 1}, 'B'))"

/-- ClickHouse expression rendering `col` like the Rust CLI's `format_value`:
    human bytes for `By` units, a percent for `utilization` metrics, else four decimals plus the unit. -/
def histValueSql (col : String) : String :=
  s!"if(isNaN({col}) OR isInfinite({col}), toString({col}), " ++
    s!"multiIf(unit = 'By', {humanBytesSql col}, " ++
    s!"position(metric, 'utilization') > 0, concat({fixedSql s!"({col} * 100)" 1}, '%'), " ++
    s!"concat({fixedSql col 4}, unit)))"

/-- Summarize each host metric series over `--since`, like Rust's `history`. -/
def historyCmd (args : List String) : IO Unit := do
  let o ← match parseArgs [] args with
    | .ok o => pure o
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  let since ← match sinceNs o "1h" with
    | .ok v => pure v
    | .error e => IO.eprintln s!"heron: {e}"; IO.Process.exit 2
  let sql := "SELECT host, metric, attrs, count() AS samples, " ++
    histValueSql "min(value)" ++ " AS min_v, " ++
    histValueSql "avg(value)" ++ " AS avg_v, " ++
    histValueSql "argMax(value, ts)" ++ " AS last_v, " ++
    "formatDateTime(toDateTime64(max(ts), 9, 'UTC'), '%Y-%m-%dT%H:%i:%SZ') AS last_at " ++
    "FROM metrics WHERE ts >= now64(9) - toIntervalNanosecond({since_ns:Int64}) " ++
    "AND ({host:String} = '' OR host = {host:String}) " ++
    "GROUP BY host, metric, kind, unit, attrs " ++
    "ORDER BY host, metric, kind, attrs LIMIT " ++ limitClamped o 100 ++ " FORMAT TabSeparated"
  let out ← Heron.ClickHouse.query sql [("since_ns", since), ("host", opt o "host" |>.getD "")]
  if out.trimAscii.isEmpty then
    IO.println "(no rows)"
  else
    IO.println (padR "HOST" 16 ++ "  " ++ padR "METRIC" 28 ++ "  " ++ padR "ATTRS" 12 ++
      "  " ++ padL "SAMPLES" 8 ++ "  " ++ padL "MIN" 12 ++ "  " ++ padL "AVG" 12 ++
      "  " ++ padL "LAST" 12 ++ "  LAST AT")
    for line in out.splitOn "\n" do
      if !line.isEmpty then
        let f := fields line
        if f.length ≥ 8 then
          IO.println (padR (clip (strAt f 0) 16) 16 ++ "  " ++
            padR (clip (strAt f 1) 28) 28 ++ "  " ++
            padR (clip (strAt f 2) 12) 12 ++ "  " ++
            padL (strAt f 3) 8 ++ "  " ++ padL (strAt f 4) 12 ++ "  " ++
            padL (strAt f 5) 12 ++ "  " ++ padL (strAt f 6) 12 ++ "  " ++ (strAt f 7))
        else
          IO.println line

end Heron.Query
