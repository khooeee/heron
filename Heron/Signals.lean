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

theorem numValue_double : numValue (some (.as_double 2.5)) = 2.5 := rfl

theorem numValue_int : (numValue (some (.as_int 7)) == (7 : Float)) = true := by native_decide

theorem numValue_none : numValue none = 0 := rfl

theorem severityNumber_unspecified :
    severityNumber .SEVERITY_NUMBER_UNSPECIFIED = 0 := rfl

theorem severityNumber_error : severityNumber .SEVERITY_NUMBER_ERROR = 17 := rfl

theorem severityNumber_fatal4 : severityNumber .SEVERITY_NUMBER_FATAL4 = 24 := rfl

theorem severityNumber_unknown : severityNumber (.«Unknown.Value» 99) = 99 := rfl

theorem severityName_unspecified : severityName 0 = "UNSPECIFIED" := by decide

theorem severityName_trace : severityName 2 = "TRACE" := by decide

theorem severityName_debug : severityName 5 = "DEBUG" := by decide

theorem severityName_info : severityName 9 = "INFO" := by decide

theorem severityName_warn : severityName 13 = "WARN" := by decide

theorem severityName_error : severityName 17 = "ERROR" := by decide

theorem severityName_fatal : severityName 21 = "FATAL" := by decide

theorem severityName_above_range : severityName 100 = "FATAL" := by decide

/-- `severityName` always lands in one of the seven OTLP severity bands. -/
theorem severityName_mem (n : Nat) :
    severityName n = "UNSPECIFIED" ∨ severityName n = "TRACE" ∨
    severityName n = "DEBUG" ∨ severityName n = "INFO" ∨
    severityName n = "WARN" ∨ severityName n = "ERROR" ∨
    severityName n = "FATAL" := by
  by_cases h0 : n = 0
  · simp [severityName, h0]
  · by_cases h1 : n ≤ 4
    · simp [severityName, h0, h1]
    · by_cases h2 : n ≤ 8
      · simp [severityName, h0, h1, h2]
      · by_cases h3 : n ≤ 12
        · simp [severityName, h0, h1, h2, h3]
        · by_cases h4 : n ≤ 16
          · simp [severityName, h0, h1, h2, h3, h4]
          · by_cases h5 : n ≤ 20
            · simp [severityName, h0, h1, h2, h3, h4, h5]
            · have hlt : 20 < n := by omega
              simp [severityName, h0, h1, h2, h3, h4, h5, hlt]

/-- A log record with no timestamp falls back to `observed_time_unix_nano`. -/
theorem flattenLog_ts_fallback :
    (flattenLog #[] ({ time_unix_nano := 0, observed_time_unix_nano := 42 }
      : logs.v1.LogRecord)).ts = 42 := by decide

/-- A log record with a timestamp keeps it over the observed time. -/
theorem flattenLog_ts_prefers_time :
    (flattenLog #[] ({ time_unix_nano := 7, observed_time_unix_nano := 42 }
      : logs.v1.LogRecord)).ts = 7 := by decide

/-- Every exported log record produces exactly one stored row. -/
theorem flattenLogs_size (req : collector.logs.v1.ExportLogsServiceRequest) :
    (flattenLogs req).size = Array.sum (req.resource_logs.map fun rl =>
      Array.sum (rl.scope_logs.map fun sl => sl.log_records.size)) := by
  simp [flattenLogs]

end Heron.Signals
