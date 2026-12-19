import Heron.Server
import Heron.ClickHouse

def isHex (s : String) : Bool :=
  !s.isEmpty && s.toList.all fun c => c.isDigit || ('a' ≤ c && c ≤ 'f') || ('A' ≤ c && c ≤ 'F')

def showTrace (traceId : String) : IO Unit := do
  if !isHex traceId then
    IO.eprintln "heron: trace id must be hex"
    IO.Process.exit 2
  let rows ← Heron.ClickHouse.query
    s!"SELECT ts, span_id, parent_span_id, service, name, kind, duration_ns, status FROM spans WHERE trace_id = '{traceId}' ORDER BY ts FORMAT TabSeparated"
  if rows.trim.isEmpty then
    IO.println s!"no spans found for trace {traceId}"
  else
    IO.println "ts\tspan_id\tparent_span_id\tservice\tname\tkind\tduration_ns\tstatus"
    IO.print rows

def listTraces : IO Unit := do
  let rows ← Heron.ClickHouse.query
    "SELECT trace_id, min(ts) AS first_seen, count() AS spans FROM spans GROUP BY trace_id ORDER BY first_seen DESC LIMIT 20 FORMAT TabSeparated"
  IO.println "trace_id\tfirst_seen\tspans"
  IO.print rows

def listLogs : IO Unit := do
  let rows ← Heron.ClickHouse.query
    "SELECT ts, service, severity, body, trace_id FROM logs ORDER BY ts DESC LIMIT 20 FORMAT TabSeparated"
  IO.println "ts\tservice\tseverity\tbody\ttrace_id"
  IO.print rows

def listMetrics : IO Unit := do
  let rows ← Heron.ClickHouse.query
    "SELECT ts, service, metric, kind, value, unit FROM metrics ORDER BY ts DESC LIMIT 20 FORMAT TabSeparated"
  IO.println "ts\tservice\tmetric\tkind\tvalue\tunit"
  IO.print rows

def usage : IO Unit :=
  IO.println "usage: heron [serve [--port 4317]] | heron trace <trace-id> | heron traces | heron logs | heron metrics"

def main (args : List String) : IO Unit := do
  match args with
  | [] => Heron.Server.serve 4317
  | ["serve"] => Heron.Server.serve 4317
  | ["serve", "--port", p] =>
      match p.toNat? with
      | some n => Heron.Server.serve n.toUInt16
      | none => usage
  | ["trace", id] => showTrace id
  | ["traces"] => listTraces
  | ["logs"] => listLogs
  | ["metrics"] => listMetrics
  | _ => usage
