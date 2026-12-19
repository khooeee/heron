import Heron.Flatten

open opentelemetry.proto Heron.Flatten

namespace Heron.Signals

structure StoredMetric where
  ts : UInt64
  service : String
  host : String
  metric : String
  kind : String
  unit : String
  value : Float
  attrs : Array (String × String)
  deriving Repr, Inhabited

structure StoredLog where
  ts : UInt64
  service : String
  host : String
  severity : String
  severityNumber : Nat
  body : String
  traceId : String
  spanId : String
  attrs : Array (String × String)
  resource : Array (String × String)
  deriving Repr, Inhabited

def numValue : Option metrics.v1.NumberDataPoint.value_Type → Float
  | some (.as_double d) => d
  | some (.as_int i) => i.toFloat
  | none => 0

def flattenNumberPoints (resource : Array (String × String)) (metric : metrics.v1.Metric)
    (kind : String) (points : Array metrics.v1.NumberDataPoint) : Array StoredMetric :=
  points.map fun p =>
    { ts := p.time_unix_nano, service := findAttr resource "service.name",
      host := findAttr resource "host.name", metric := metric.name, kind,
      unit := metric.unit, value := numValue p.value, attrs := attrsToPairs p.attributes }

def flattenMetric (resource : Array (String × String)) (metric : metrics.v1.Metric) :
    Array StoredMetric :=
  match metric.data with
  | some (.gauge g) => flattenNumberPoints resource metric "gauge" g.data_points
  | some (.sum s) => flattenNumberPoints resource metric "sum" s.data_points
  | some (.histogram h) => h.data_points.map fun p =>
      let count := p.count.toFloat
      { ts := p.time_unix_nano, service := findAttr resource "service.name",
        host := findAttr resource "host.name", metric := metric.name, kind := "histogram",
        unit := metric.unit, value := if count > 0 then (p.sum.getD 0) / count else 0,
        attrs := attrsToPairs p.attributes ++ #[("__count", toString p.count),
          ("__sum", toString (p.sum.getD 0)),
          ("__buckets", String.intercalate "," (p.bucket_counts.toList.map toString)),
          ("__bounds", String.intercalate "," (p.explicit_bounds.toList.map toString))] }
  | some (.exponential_histogram h) => h.data_points.map fun p =>
      let count := p.count.toFloat
      { ts := p.time_unix_nano, service := findAttr resource "service.name",
        host := findAttr resource "host.name", metric := metric.name,
        kind := "exponential_histogram", unit := metric.unit,
        value := if count > 0 then (p.sum.getD 0) / count else 0,
        attrs := attrsToPairs p.attributes ++ #[("__count", toString p.count),
          ("__sum", toString (p.sum.getD 0))] }
  | some (.summary s) => s.data_points.flatMap fun p =>
      p.quantile_values.map fun q =>
        { ts := p.time_unix_nano, service := findAttr resource "service.name",
          host := findAttr resource "host.name", metric := metric.name, kind := "summary",
          unit := metric.unit, value := q.value,
          attrs := attrsToPairs p.attributes ++ #[("__quantile", toString q.quantile),
            ("__count", toString p.count), ("__sum", toString p.sum)] }
  | none => #[]

def flattenMetrics (req : collector.metrics.v1.ExportMetricsServiceRequest) :
    Array StoredMetric :=
  req.resource_metrics.flatMap fun rm =>
    let resource := attrsToPairs ((rm.resource.map (·.attributes)).getD #[])
    rm.scope_metrics.flatMap fun sm => sm.metrics.flatMap (flattenMetric resource)

def severityNumber : logs.v1.SeverityNumber → Nat
  | .SEVERITY_NUMBER_UNSPECIFIED => 0
  | .SEVERITY_NUMBER_TRACE => 1 | .SEVERITY_NUMBER_TRACE2 => 2
  | .SEVERITY_NUMBER_TRACE3 => 3 | .SEVERITY_NUMBER_TRACE4 => 4
  | .SEVERITY_NUMBER_DEBUG => 5 | .SEVERITY_NUMBER_DEBUG2 => 6
  | .SEVERITY_NUMBER_DEBUG3 => 7 | .SEVERITY_NUMBER_DEBUG4 => 8
  | .SEVERITY_NUMBER_INFO => 9 | .SEVERITY_NUMBER_INFO2 => 10
  | .SEVERITY_NUMBER_INFO3 => 11 | .SEVERITY_NUMBER_INFO4 => 12
  | .SEVERITY_NUMBER_WARN => 13 | .SEVERITY_NUMBER_WARN2 => 14
  | .SEVERITY_NUMBER_WARN3 => 15 | .SEVERITY_NUMBER_WARN4 => 16
  | .SEVERITY_NUMBER_ERROR => 17 | .SEVERITY_NUMBER_ERROR2 => 18
  | .SEVERITY_NUMBER_ERROR3 => 19 | .SEVERITY_NUMBER_ERROR4 => 20
  | .SEVERITY_NUMBER_FATAL => 21 | .SEVERITY_NUMBER_FATAL2 => 22
  | .SEVERITY_NUMBER_FATAL3 => 23 | .SEVERITY_NUMBER_FATAL4 => 24
  | .«Unknown.Value» n => n.toNatClampNeg

def severityName (n : Nat) : String :=
  if n == 0 then "UNSPECIFIED" else if n ≤ 4 then "TRACE" else if n ≤ 8 then "DEBUG"
  else if n ≤ 12 then "INFO" else if n ≤ 16 then "WARN" else if n ≤ 20 then "ERROR"
  else "FATAL"

def flattenLog (resource : Array (String × String)) (rec : logs.v1.LogRecord) : StoredLog :=
  let num := severityNumber rec.severity_number
  { ts := if rec.time_unix_nano != 0 then rec.time_unix_nano else rec.observed_time_unix_nano,
    service := findAttr resource "service.name", host := findAttr resource "host.name",
    severity := if rec.severity_text.isEmpty then severityName num else rec.severity_text,
    severityNumber := num,
    body := anyValueToString (rec.body.getD ⟨none, ∅⟩),
    traceId := toHex rec.trace_id, spanId := toHex rec.span_id,
    attrs := attrsToPairs rec.attributes, resource }

def flattenLogs (req : collector.logs.v1.ExportLogsServiceRequest) : Array StoredLog :=
  req.resource_logs.flatMap fun rl =>
    let resource := attrsToPairs ((rl.resource.map (·.attributes)).getD #[])
    rl.scope_logs.flatMap fun sl => sl.log_records.map (flattenLog resource)

def metricToJsonRow (m : StoredMetric) : String :=
  "{" ++ String.intercalate ", " [
    s!"\"ts\":\"{formatTs m.ts}\"", s!"\"host\":\"{escapeJson m.host}\"",
    s!"\"service\":\"{escapeJson m.service}\"", s!"\"metric\":\"{escapeJson m.metric}\"",
    s!"\"kind\":\"{m.kind}\"", s!"\"unit\":\"{escapeJson m.unit}\"",
    s!"\"value\":{m.value}", s!"\"attrs\":{pairsToJson m.attrs}"] ++ "}"

def logToJsonRow (l : StoredLog) : String :=
  "{" ++ String.intercalate ", " [
    s!"\"ts\":\"{formatTs l.ts}\"", s!"\"service\":\"{escapeJson l.service}\"",
    s!"\"host\":\"{escapeJson l.host}\"", s!"\"severity\":\"{escapeJson l.severity}\"",
    s!"\"severity_number\":{l.severityNumber}", s!"\"body\":\"{escapeJson l.body}\"",
    s!"\"trace_id\":\"{l.traceId}\"", s!"\"span_id\":\"{l.spanId}\"",
    s!"\"attrs\":{pairsToJson l.attrs}", s!"\"resource\":{pairsToJson l.resource}"] ++ "}"

end Heron.Signals
