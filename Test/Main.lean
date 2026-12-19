import Heron.Flatten

open Heron.Flatten opentelemetry.proto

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
  IO.println "all tests passed"
