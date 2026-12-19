import Heron.Flatten
import Heron.Signals

open Heron.Flatten Heron.Signals opentelemetry.proto

def check (name : String) (cond : Bool) : IO Unit := do
  if cond then IO.println s!"ok {name}" else throw (IO.userError s!"FAIL {name}")

def main : IO Unit := do
  check "hex" (toHex ⟨#[0xde, 0xad, 0xbe, 0xef]⟩ == "deadbeef")
  check "ts epoch" (formatTs 0 == "1970-01-01 00:00:00.000000000")
  check "ts known" (formatTs 1700000000123456789 == "2023-11-14 22:13:20.123456789")
  let span : trace.v1.Span := {
    trace_id := ⟨#[1, 2]⟩, span_id := ⟨#[3]⟩,
    name := "op", start_time_unix_nano := 100, end_time_unix_nano := 250 }
  let svcValue : common.v1.AnyValue := ⟨some (.string_value "svc"), ∅⟩
  let resource : resource.v1.Resource :=
    { attributes := #[{ key := "service.name", value := some svcValue }] }
  let req : collector.trace.v1.ExportTraceServiceRequest := {
    resource_spans := #[{
      resource := some resource,
      scope_spans := #[{ spans := #[span] }] }] }
  let flat := flatten req
  check "flatten count" (flat.size == 1)
  check "flatten fields" (flat[0]!.service == "svc" && flat[0]!.durationNs == 150
    && flat[0]!.traceId == "0102")
  check "json row" ((toJsonRow flat[0]!).contains "\"name\":\"op\"")
  let point : metrics.v1.NumberDataPoint :=
    { time_unix_nano := 500, value := some (.as_int 7) }
  let metric : metrics.v1.Metric :=
    { name := "queue.depth", unit := "1",
      data := some (.gauge ({ data_points := #[point] } : metrics.v1.Gauge)) }
  let scopeMetric : metrics.v1.ScopeMetrics := { metrics := #[metric] }
  let resMetric : metrics.v1.ResourceMetrics :=
    { resource := some resource, scope_metrics := #[scopeMetric] }
  let mreq : collector.metrics.v1.ExportMetricsServiceRequest :=
    { resource_metrics := #[resMetric] }
  let mflat := flattenMetrics mreq
  check "metric count" (mflat.size == 1)
  check "metric fields" (mflat[0]!.metric == "queue.depth" && mflat[0]!.kind == "gauge"
    && mflat[0]!.value == 7.0 && mflat[0]!.service == "svc")
  check "metric json" ((metricToJsonRow mflat[0]!).contains "\"value\":7.000000")
  let histPoint : metrics.v1.HistogramDataPoint :=
    { time_unix_nano := 600, count := 4, sum := some 10.0,
      bucket_counts := #[1, 3], explicit_bounds := #[5.0] }
  let hist : metrics.v1.Metric :=
    { name := "latency",
      data := some (.histogram ({ data_points := #[histPoint] } : metrics.v1.Histogram)) }
  let hflat := flattenMetric #[("service.name", "svc")] hist
  check "histogram mean" (hflat.size == 1 && hflat[0]!.value == 2.5)
  let logRec : logs.v1.LogRecord :=
    { time_unix_nano := 700,
      severity_number := .SEVERITY_NUMBER_ERROR, body := some ⟨some (.string_value "boom"), ∅⟩,
      trace_id := ⟨#[0xaa]⟩ }
  let scopeLogs : logs.v1.ScopeLogs := { log_records := #[logRec] }
  let resLogs : logs.v1.ResourceLogs :=
    { resource := some resource, scope_logs := #[scopeLogs] }
  let lreq : collector.logs.v1.ExportLogsServiceRequest :=
    { resource_logs := #[resLogs] }
  let lflat := flattenLogs lreq
  check "log fields" (lflat.size == 1 && lflat[0]!.severity == "ERROR"
    && lflat[0]!.severityNumber == 17 && lflat[0]!.body == "boom"
    && lflat[0]!.traceId == "aa")
  check "log json" ((logToJsonRow lflat[0]!).contains "\"severity\":\"ERROR\"")
  IO.println "all tests passed"
