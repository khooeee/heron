import Lean.Data.Json
import Heron.ClickHouse
import Heron.Duration

namespace Heron.Json

open Lean

/-! ### Json field access -/

/-- The value at `k`, or `Json.null` when absent or not an object. -/
def fieldD (j : Json) (k : String) : Json := Json.getObjValD j k

/-- A `Json` number with no fractional part, as a `Nat`. -/
def jsonNat? (j : Json) : Option Nat :=
  match j with
  | Json.num n => if n.exponent == 0 then n.mantissa.toNat? else none
  | _ => none

def optStr (j : Json) (k : String) : Option String :=
  match Json.getObjVal? j k with
  | .ok (Json.str s) => some s
  | _ => none

def optNat (j : Json) (k : String) : Option Nat :=
  match Json.getObjVal? j k with
  | .ok v => jsonNat? v
  | _ => none

def optBool (j : Json) (k : String) : Bool :=
  match Json.getObjVal? j k with
  | .ok (Json.bool b) => b
  | _ => false

/-- A duration argument in nanoseconds; absent keys take `fallback` (itself a duration
    string, or `none` for zero). -/
def durationNsArg (args : Json) (key : String) (fallback : Option String) : Except String Nat := do
  match optStr args key with
  | some d =>
      match Heron.Duration.parse d with
      | some ns => pure ns
      | none => throw s!"bad {key}: {d} (use 500ms, 90s, 15m, 1h, 7d)"
  | none =>
      match fallback with
      | none => pure 0
      | some f =>
          match Heron.Duration.parse f with
          | some ns => pure ns
          | none => throw s!"bad default {key}"

/-! ### ClickHouse rows as JSON -/

/-- Run a `FORMAT JSONEachRow` query and parse each line into a `Json` object. -/
def queryRows (sql : String) (params : List (String × String) := []) : IO (Array Json) := do
  let out ← Heron.ClickHouse.query sql params
  let mut rows := #[]
  for line in out.splitOn "\n" do
    if !line.isEmpty then
      match Json.parse line with
      | .ok j => rows := rows.push j
      | .error e => throw (IO.userError s!"ClickHouse returned a bad row: {e}")
  return rows

end Heron.Json
