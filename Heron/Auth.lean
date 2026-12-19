namespace Heron.Auth

/-- Extract the token from an `Authorization: Bearer …` header value. -/
def bearer? (header : Option String) : Option String :=
  match header with
  | some v =>
    if v.startsWith "Bearer " then some (v.dropPrefix "Bearer ").toString else none
  | none => none

/-- Bearer check matching the Rust server: no configured token means open
    access; otherwise the header must carry the exact token. -/
def authorize (expected : Option String) (header : Option String) : Bool :=
  match expected with
  | none => true
  | some want =>
    match bearer? header with
    | none => false
    | some got =>
      let w := want.toList
      let g := got.toList
      w.length == g.length && (w.zip g).foldl (fun acc (a, b) => acc && a == b) true

end Heron.Auth
