namespace Heron.Text

/-- Truncate `s` to `w` characters, ending in `…` when cut. -/
def clip (s : String) (w : Nat) : String :=
  if s.length ≤ w then s else ((s.take (w - 1)).toString) ++ "…"

/-- All characters are ASCII hex digits; used for trace and span IDs. -/
def isHex (s : String) : Bool :=
  !s.isEmpty && s.toList.all fun c => c.isDigit || ('a' ≤ c && c ≤ 'f') || ('A' ≤ c && c ≤ 'F')

end Heron.Text
