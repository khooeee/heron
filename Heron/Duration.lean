namespace Heron.Duration

/-- Nanoseconds per unit suffix. -/
def unitNanos : String → Option Nat
  | "ms" => some 1_000_000
  | "s" => some 1_000_000_000
  | "m" => some 60_000_000_000
  | "h" => some 3_600_000_000_000
  | "d" => some 86_400_000_000_000
  | _ => none

/-- Parse `500ms`, `90s`, `15m`, `1h`, or `7d` into nanoseconds. -/
def parse (text : String) : Option Nat := do
  let t := text.trimAscii.toString
  let digits := t.toList.takeWhile fun c => c.isDigit
  if digits.isEmpty then none else
  let numStr := String.ofList digits
  let num ← numStr.toNat?
  let unit := (t.drop digits.length).toString
  let mul ← unitNanos unit
  if num == 0 then none else some (num * mul)

/-- Format nanoseconds like the Rust CLI: `50µs`, `205.2ms`, `5.24s`, `2m05s`. -/
def format (nanos : Int) : String :=
  let n := nanos.natAbs
  if n < 1_000 then s!"{n}ns"
  else if n < 1_000_000 then s!"{n / 1_000}µs"
  else if n < 1_000_000_000 then
    let d := (n + 50_000) / 100_000
    s!"{d / 10}.{d % 10}ms"
  else if n < 60_000_000_000 then
    let d := (n + 5_000_000) / 10_000_000
    s!"{d / 100}.{(d % 100) / 10}{d % 10}s"
  else
    let s := n / 1_000_000_000
    let sec := s % 60
    s!"{s / 60}m{if sec < 10 then "0" else ""}{sec}s"

theorem parse_ms : parse "500ms" = some 500_000_000 := by native_decide

theorem parse_seconds : parse "90s" = some 90_000_000_000 := by native_decide

theorem parse_minutes : parse "15m" = some 900_000_000_000 := by native_decide

theorem parse_hours : parse "1h" = some 3_600_000_000_000 := by native_decide

theorem parse_days : parse "7d" = some 604_800_000_000_000 := by native_decide

theorem parse_rejects_zero : parse "0s" = none := by native_decide

theorem parse_rejects_bad_unit : parse "5x" = none := by native_decide

theorem parse_rejects_no_digits : parse "ms" = none := by native_decide

theorem parse_rejects_empty : parse "" = none := by native_decide

theorem format_zero : format 0 = "0ns" := by decide

theorem format_subsecond : format 999 = "999ns" := by decide

theorem format_micros : format 50_000 = "50µs" := by decide

theorem format_millis : format 205_200_000 = "205.2ms" := by decide

theorem format_seconds : format 5_240_000_000 = "5.24s" := by decide

theorem format_minutes : format 125_000_000_000 = "2m05s" := by decide

theorem format_negative_is_absolute : format (-5) = "5ns" := by decide

end Heron.Duration
