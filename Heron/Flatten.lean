import Heron.Protocol

open opentelemetry.proto

namespace Heron.Flatten

/-- One span flattened for storage. Pure data, no IO. -/
structure StoredSpan where
  traceId : String
  spanId : String
  parentSpanId : String
  service : String
  host : String
  name : String
  kind : String
  startNs : UInt64
  durationNs : Int
  status : String
  statusMessage : String
  attrs : Array (String × String)
  resource : Array (String × String)
  deriving Repr, Inhabited

def hexDigit (n : Nat) : Char :=
  "0123456789abcdef".toList[n]?.getD '0'

def toHex (bytes : ByteArray) : String :=
  String.mk (bytes.data.toList.flatMap fun b =>
    [hexDigit (b.toNat / 16), hexDigit (b.toNat % 16)])

partial def anyValueToString : common.v1.AnyValue → String
  | ⟨some (.string_value s), _⟩ => s
  | ⟨some (.bool_value b), _⟩ => toString b
  | ⟨some (.int_value i), _⟩ => toString i
  | ⟨some (.double_value d), _⟩ => toString d
  | ⟨some (.bytes_value b), _⟩ => toHex b
  | ⟨some (.array_value a), _⟩ =>
      "[" ++ String.intercalate ", " (a.values.toList.map anyValueToString) ++ "]"
  | ⟨some (.kvlist_value l), _⟩ =>
      "{" ++ String.intercalate ", "
        (l.values.toList.map fun kv => s!"{kv.key}={anyValueToString (kv.value.getD ⟨none, ∅⟩)}") ++ "}"
  | _ => ""

def attrsToPairs (attrs : Array common.v1.KeyValue) : Array (String × String) :=
  attrs.map fun kv => (kv.key, anyValueToString (kv.value.getD ⟨none, ∅⟩))

def findAttr (pairs : Array (String × String)) (key : String) : String :=
  (pairs.find? (·.1 == key)).map (·.2) |>.getD ""

def kindToString : trace.v1.Span.SpanKind → String
  | .SPAN_KIND_INTERNAL => "internal"
  | .SPAN_KIND_SERVER => "server"
  | .SPAN_KIND_CLIENT => "client"
  | .SPAN_KIND_PRODUCER => "producer"
  | .SPAN_KIND_CONSUMER => "consumer"
  | .SPAN_KIND_UNSPECIFIED => "unspecified"
  | .«Unknown.Value» n => s!"unknown({n})"

def statusToString : trace.v1.Status.StatusCode → String
  | .STATUS_CODE_OK => "ok"
  | .STATUS_CODE_ERROR => "error"
  | .STATUS_CODE_UNSET => "unset"
  | .«Unknown.Value» n => s!"unknown({n})"

def flattenSpan (resource : Array (String × String)) (span : trace.v1.Span) : StoredSpan :=
  let service := findAttr resource "service.name"
  let host := findAttr resource "host.name"
  { traceId := toHex span.trace_id
    spanId := toHex span.span_id
    parentSpanId := toHex span.parent_span_id
    service, host
    name := span.name
    kind := kindToString span.kind
    startNs := span.start_time_unix_nano
    durationNs := (span.end_time_unix_nano.toNat : Int) - span.start_time_unix_nano.toNat
    status := statusToString (span.status.map (·.code) |>.getD .STATUS_CODE_UNSET)
    statusMessage := span.status.map (·.message) |>.getD ""
    attrs := attrsToPairs span.attributes
    resource }

/-- Flatten a whole export request. Pure, so it can be proved about later. -/
def flatten (req : collector.trace.v1.ExportTraceServiceRequest) : Array StoredSpan :=
  req.resource_spans.flatMap fun rs =>
    let resource := attrsToPairs ((rs.resource.map (·.attributes)).getD #[])
    rs.scope_spans.flatMap fun ss => ss.spans.map (flattenSpan resource)

/-- Format Unix nanoseconds as a UTC `DateTime64(9)` literal for ClickHouse. -/
def formatTs (nanos : UInt64) : String :=
  let total := nanos.toNat
  let secs := total / 1_000_000_000
  let frac := total % 1_000_000_000
  let days := secs / 86400
  let daySecs := secs % 86400
  -- Civil-from-days (Howard Hinnant's algorithm).
  let z := (days : Int) + 719468
  let era := (if z >= 0 then z else z - 146096) / 146097
  let doe := z - era * 146097
  let yoe := (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
  let y := yoe + era * 400
  let doy := doe - (365 * yoe + yoe / 4 - yoe / 100)
  let mp := (5 * doy + 2) / 153
  let d := doy - (153 * mp + 2) / 5 + 1
  let m := if mp < 10 then mp + 3 else mp - 9
  let year := if m <= 2 then y + 1 else y
  let pad (n : Int) (w : Nat) : String :=
    let s := toString n.natAbs
    String.mk (List.replicate (w - s.length) '0') ++ s
  let fracStr := pad (frac : Int) 9
  s!"{pad year 4}-{pad m 2}-{pad d 2} {pad (daySecs / 3600 : Nat) 2}:{pad ((daySecs / 60) % 60 : Nat) 2}:{pad (daySecs % 60 : Nat) 2}.{fracStr}"

def escapeJson (s : String) : String :=
  String.mk (s.toList.flatMap fun c =>
    match c with
    | '"' => ['\\', '"']
    | '\\' => ['\\', '\\']
    | '\n' => ['\\', 'n']
    | '\r' => ['\\', 'r']
    | '\t' => ['\\', 't']
    | c => [c])

def pairsToJson (pairs : Array (String × String)) : String :=
  "{" ++ String.intercalate ", "
    (pairs.toList.map fun (k, v) => s!"\"{escapeJson k}\":\"{escapeJson v}\"") ++ "}"

/-- One `JSONEachRow` line for the `spans` table. -/
def toJsonRow (s : StoredSpan) : String :=
  "{" ++ String.intercalate ", " [
    s!"\"ts\":\"{formatTs s.startNs}\"",
    s!"\"trace_id\":\"{s.traceId}\"",
    s!"\"span_id\":\"{s.spanId}\"",
    s!"\"parent_span_id\":\"{s.parentSpanId}\"",
    s!"\"service\":\"{escapeJson s.service}\"",
    s!"\"host\":\"{escapeJson s.host}\"",
    s!"\"name\":\"{escapeJson s.name}\"",
    s!"\"kind\":\"{s.kind}\"",
    s!"\"duration_ns\":{s.durationNs}",
    s!"\"status\":\"{s.status}\"",
    s!"\"status_message\":\"{escapeJson s.statusMessage}\"",
    s!"\"attrs\":{pairsToJson s.attrs}",
    s!"\"resource\":{pairsToJson s.resource}"
  ] ++ "}"

end Heron.Flatten
