import Std.Http
import Protobuf.Json
import Heron.Protocol
import Heron.Flatten
import Heron.Signals
import Heron.ClickHouse
import Heron.Auth

open Std Http Async opentelemetry.proto

namespace Heron.Http

/-- Largest OTLP/HTTP request body accepted, matching the Rust server's 8 MiB cap. -/
def maxBodyBytes : UInt64 := 8 * 1024 * 1024

def isJson (req : Request Body.Stream) : Bool :=
  match req.line.headers.get? Header.Name.contentType with
  | some v => (toString v).contains "json"
  | none => false

def storeTraces (req : collector.trace.v1.ExportTraceServiceRequest) : IO Unit := do
  let spans := Heron.Flatten.flatten req
  Heron.ClickHouse.insertSpans spans
  IO.println s!"heron: stored {spans.size} span(s)"

def storeMetrics (req : collector.metrics.v1.ExportMetricsServiceRequest) : IO Unit := do
  let rows := Heron.Signals.flattenMetrics req
  Heron.ClickHouse.insertMetrics rows
  IO.println s!"heron: stored {rows.size} metric point(s)"

def storeLogs (req : collector.logs.v1.ExportLogsServiceRequest) : IO Unit := do
  let rows := Heron.Signals.flattenLogs req
  Heron.ClickHouse.insertLogs rows
  IO.println s!"heron: stored {rows.size} log record(s)"

/-- Decode `body` as the OTLP export for `path`, then store it.
    Errors starting with "invalid" are client errors (400); anything else means
    the store failed (503), which tells OTLP senders to retry. They drop the batch on a 500. -/
def dispatch (path : String) (json : Bool) (body : ByteArray) : IO (Except String Unit) := do
  try
    if json then
      let text ← match String.fromUTF8? body with
        | some t => pure t
        | none => return .error "invalid UTF-8 body"
      match path with
      | "/v1/traces" =>
        match ← Protobuf.Json.fromJsonString text collector.trace.v1.ExportTraceServiceRequest with
        | .error e => return .error s!"invalid trace request: {e}"
        | .ok req => storeTraces req
      | "/v1/metrics" =>
        match ← Protobuf.Json.fromJsonString text collector.metrics.v1.ExportMetricsServiceRequest with
        | .error e => return .error s!"invalid metrics request: {e}"
        | .ok req => storeMetrics req
      | _ =>
        match ← Protobuf.Json.fromJsonString text collector.logs.v1.ExportLogsServiceRequest with
        | .error e => return .error s!"invalid logs request: {e}"
        | .ok req => storeLogs req
    else
      match path with
      | "/v1/traces" =>
        match Protobuf.decodeThe collector.trace.v1.ExportTraceServiceRequest body with
        | .error e => return .error s!"invalid trace request: {e}"
        | .ok req => storeTraces req
      | "/v1/metrics" =>
        match Protobuf.decodeThe collector.metrics.v1.ExportMetricsServiceRequest body with
        | .error e => return .error s!"invalid metrics request: {e}"
        | .ok req => storeMetrics req
      | _ =>
        match Protobuf.decodeThe collector.logs.v1.ExportLogsServiceRequest body with
        | .error e => return .error s!"invalid logs request: {e}"
        | .ok req => storeLogs req
    return .ok ()
  catch e => return .error s!"store failed: {e}"

def success (json : Bool) : ContextAsync (Response Body.Any) := do
  if json then
    Response.ok |>.json "{}"
  else
    match Protobuf.encode ({} : collector.trace.v1.ExportTraceServiceResponse) with
    | .ok bytes =>
        Response.ok
          |>.header! "Content-Type" "application/x-protobuf"
          |>.fromBytes bytes
    | .error _ => Response.ok |>.text ""

def handle (token : Option String) (req : Request Body.Stream) : ContextAsync (Response Body.Any) := do
  let path := toString req.line.uri.path
  if !(path == "/v1/traces" || path == "/v1/metrics" || path == "/v1/logs") then
    Response.notFound |>.text "not found"
  else if req.line.method != .post then
    Response.withStatus .methodNotAllowed |>.text "method not allowed"
  else if !Heron.Auth.authorize token
      (req.line.headers.get? Header.Name.authorization |>.map toString) then
    Response.unauthorized |>.text "unauthorized"
  else
    let json := isJson req
    try
      let body : ByteArray ← req.body.readAll (maximumSize := some maxBodyBytes)
      match ← dispatch path json body with
      | .error msg =>
          if msg.startsWith "invalid" then
            Response.badRequest |>.text msg
          else
            IO.eprintln s!"heron: {msg}"
            Response.serviceUnavailable |>.text msg
      | .ok () => success json
    catch _ =>
      Response.badRequest |>.text "request body too large or unreadable"

/-- Start the OTLP/HTTP server on `port` (HTTP/1.1, POST /v1/{traces,metrics,logs}).
    Plaintext only: terminate TLS at a proxy when serving beyond loopback. -/
def serve (port : UInt16) (token : Option String) : IO Unit := do
  IO.println s!"heron: listening for OTLP/HTTP on 127.0.0.1:{port}"
  Async.block do
    let addr : Net.SocketAddress := .v4 ⟨.ofParts 127 0 0 1, port⟩
    let server ← Server.serve addr (Std.Http.Server.Handler.ofFn (handle token))
    server.waitShutdown

end Heron.Http
