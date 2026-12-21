import Grpc.Server
import Grpc.Tls
import H2.Server
import Heron.Protocol
import Heron.Flatten
import Heron.Signals
import Heron.ClickHouse
import Heron.Auth

open opentelemetry.proto

namespace Heron.Server

def encodeResponse {α : Type} [Protobuf.ProtoMessage α] (v : α) : ByteArray :=
  match Protobuf.encode v with
  | .ok b => b
  | .error _ => ByteArray.empty

/-- The status for a failed store. OTLP senders retry on `UNAVAILABLE`; they drop the
    batch on `INTERNAL`. -/
def storeFailed (e : IO.Error) : Grpc.Status := Grpc.Status.unavailable (toString e)

/-- Reject unauthenticated calls before touching the request body. -/
def checkAuth (token : Option String) (ctx : Grpc.ServerCallContext) : Option Grpc.Status :=
  if Heron.Auth.authorize token (ctx.metadata.get? "authorization") then none
  else some (Grpc.Status.unauthenticated "unauthorized")

def traceHandler (token : Option String) (ctx : Grpc.ServerCallContext)
    (reqBytes : ByteArray) : IO (ByteArray × Grpc.Status) := do
  if let some st := checkAuth token ctx then
    return (ByteArray.empty, st)
  match Protobuf.decodeThe collector.trace.v1.ExportTraceServiceRequest reqBytes with
  | .error e => return (ByteArray.empty, Grpc.Status.invalidArgument (toString e))
  | .ok req =>
    try
      let spans := Heron.Flatten.flatten req
      Heron.ClickHouse.insertSpans spans
      IO.println s!"heron: stored {spans.size} span(s)"
      return (encodeResponse ({} : collector.trace.v1.ExportTraceServiceResponse), Grpc.Status.ok)
    catch e =>
      IO.eprintln s!"heron: store failed: {e}"
      return (ByteArray.empty, storeFailed e)

def metricsHandler (token : Option String) (ctx : Grpc.ServerCallContext)
    (reqBytes : ByteArray) : IO (ByteArray × Grpc.Status) := do
  if let some st := checkAuth token ctx then
    return (ByteArray.empty, st)
  match Protobuf.decodeThe collector.metrics.v1.ExportMetricsServiceRequest reqBytes with
  | .error e => return (ByteArray.empty, Grpc.Status.invalidArgument (toString e))
  | .ok req =>
    try
      let rows := Heron.Signals.flattenMetrics req
      Heron.ClickHouse.insertMetrics rows
      IO.println s!"heron: stored {rows.size} metric point(s)"
      return (encodeResponse ({} : collector.metrics.v1.ExportMetricsServiceResponse), Grpc.Status.ok)
    catch e =>
      IO.eprintln s!"heron: store failed: {e}"
      return (ByteArray.empty, storeFailed e)

def logsHandler (token : Option String) (ctx : Grpc.ServerCallContext)
    (reqBytes : ByteArray) : IO (ByteArray × Grpc.Status) := do
  if let some st := checkAuth token ctx then
    return (ByteArray.empty, st)
  match Protobuf.decodeThe collector.logs.v1.ExportLogsServiceRequest reqBytes with
  | .error e => return (ByteArray.empty, Grpc.Status.invalidArgument (toString e))
  | .ok req =>
    try
      let rows := Heron.Signals.flattenLogs req
      Heron.ClickHouse.insertLogs rows
      IO.println s!"heron: stored {rows.size} log record(s)"
      return (encodeResponse ({} : collector.logs.v1.ExportLogsServiceResponse), Grpc.Status.ok)
    catch e =>
      IO.eprintln s!"heron: store failed: {e}"
      return (ByteArray.empty, storeFailed e)

/-- Largest OTLP request accepted, matching the Rust server's 8 MiB message cap. -/
def maxMsgSize : Nat := 8 * 1024 * 1024

def build (token : Option String) : Grpc.Server :=
  { Grpc.Server.empty with maxMsgSize }
    |> (Grpc.Server.registerWithContext · "opentelemetry.proto.collector.trace.v1.TraceService" "Export" (traceHandler token))
    |> (Grpc.Server.registerWithContext · "opentelemetry.proto.collector.metrics.v1.MetricsService" "Export" (metricsHandler token))
    |> (Grpc.Server.registerWithContext · "opentelemetry.proto.collector.logs.v1.LogsService" "Export" (logsHandler token))

/-- Serve OTLP/gRPC on loopback, plaintext or TLS when a cert/key pair is given. -/
def serve (port : UInt16) (token : Option String)
    (tls : Option (System.FilePath × System.FilePath)) : IO Unit := do
  match tls with
  | some (cert, key) =>
    IO.println s!"heron: listening for OTLP/gRPC+TLS on 127.0.0.1:{port}"
    Grpc.Server.serveTls (build token) { certPath := some cert, keyPath := some key }
      { host := "127.0.0.1", port }
  | none =>
    IO.println s!"heron: listening for OTLP/gRPC on 127.0.0.1:{port}"
    Grpc.Server.serveH2c (build token) { host := "127.0.0.1", port }

end Heron.Server
