import Heron.Server
import Heron.Http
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
  IO.println "usage: heron [serve [--port 4317] [--http-port 4318]] | heron trace <trace-id> | heron traces | heron logs | heron metrics"

def serveArgs (args : List String) : IO Unit := do
  let rec loop (grpcPort httpPort : UInt16) (rest : List String) : IO Unit := do
    match rest with
    | [] => do
        Heron.ClickHouse.migrate
        if httpPort != 0 then
          let _ ← IO.asTask (Heron.Http.serve httpPort)
        Heron.Server.serve grpcPort
    | "--port" :: v :: more =>
        match v.toNat? with
        | some n => loop n.toUInt16 httpPort more
        | none => usage
    | "--http-port" :: v :: more =>
        match v.toNat? with
        | some n => loop grpcPort n.toUInt16 more
        | none => usage
    | _ :: more => loop grpcPort httpPort more
  loop 4317 4318 args

def main (args : List String) : IO Unit := do
  match args with
  | [] => serveArgs []
  | "serve" :: rest => serveArgs rest
  | ["trace", id] => showTrace id
  | ["traces"] => listTraces
  | ["logs"] => listLogs
  | ["metrics"] => listMetrics
  | _ => usage
