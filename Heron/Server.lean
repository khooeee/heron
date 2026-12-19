import Grpc.Server
import H2.Server
import Heron.Protocol
import Heron.Flatten
import Heron.Signals
import Heron.ClickHouse

open opentelemetry.proto

namespace Heron.Server

def encodeResponse {α : Type} [Protobuf.ProtoMessage α] (v : α) : ByteArray :=
  match Protobuf.encode v with
  | .ok b => b
  | .error _ => ByteArray.empty

def traceHandler (reqBytes : ByteArray) : IO (ByteArray × Grpc.Status) := do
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
      return (ByteArray.empty, Grpc.Status.internal (toString e))

def metricsHandler (reqBytes : ByteArray) : IO (ByteArray × Grpc.Status) := do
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
      return (ByteArray.empty, Grpc.Status.internal (toString e))

def logsHandler (reqBytes : ByteArray) : IO (ByteArray × Grpc.Status) := do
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
      return (ByteArray.empty, Grpc.Status.internal (toString e))

def build : Grpc.Server :=
  Grpc.Server.empty
    |> (Grpc.Server.register · "opentelemetry.proto.collector.trace.v1.TraceService" "Export" traceHandler)
    |> (Grpc.Server.register · "opentelemetry.proto.collector.metrics.v1.MetricsService" "Export" metricsHandler)
    |> (Grpc.Server.register · "opentelemetry.proto.collector.logs.v1.LogsService" "Export" logsHandler)

def serve (port : UInt16) : IO Unit := do
  Heron.ClickHouse.migrate
  IO.println s!"heron: listening for OTLP/gRPC on 127.0.0.1:{port}"
  Grpc.Server.serveH2c build { host := "127.0.0.1", port }

end Heron.Server
