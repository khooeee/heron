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
  let t := text.trim
  let digits := t.toList.takeWhile fun c => c.isDigit
  if digits.isEmpty then none else
  let numStr := String.mk digits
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
    s!"{s / 60}m{s % 60}s"

end Heron.Duration
