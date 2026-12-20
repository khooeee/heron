namespace Heron.Auth

/-- Extract the token from an `Authorization: Bearer …` header value. -/
def bearer? (header : Option String) : Option String :=
  match header with
  | some v =>
    let l := v.toList
    let pfx := "Bearer ".toList
    if _h : l.take pfx.length = pfx then
      some (String.ofList (l.drop pfx.length))
    else none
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

theorem bearer?_prefix (token : String) :
    bearer? (some ("Bearer " ++ token)) = some token := by
  have htake : ("Bearer " ++ token).toList.take "Bearer ".toList.length
      = "Bearer ".toList := by
    rw [String.toList_append]; exact List.take_left
  have hdrop : ("Bearer " ++ token).toList.drop "Bearer ".toList.length
      = token.toList := by
    rw [String.toList_append]; exact List.drop_left
  simp only [bearer?]
  rw [dif_pos htake, hdrop, String.ofList_toList]

theorem bearer?_rejects_non_bearer : bearer? (some "Basic abc") = none := by decide

theorem bearer?_rejects_no_header : bearer? none = none := by simp [bearer?]

/-- `l.zip l` folded with per-character equality is always true. -/
theorem foldl_zip_self (l : List Char) :
    (l.zip l).foldl (fun (acc : Bool) (p : Char × Char) => acc && p.1 == p.2) true
      = true := by
  induction l with
  | nil => rfl
  | cons x xs ih =>
    simp only [List.zip_cons_cons, List.foldl_cons]
    simp [ih]

theorem authorize_open (header : Option String) : authorize none header = true := rfl

theorem authorize_accepts (token : String) :
    authorize (some token) (some ("Bearer " ++ token)) = true := by
  simp only [authorize]
  rw [bearer?_prefix]
  simp [foldl_zip_self]

theorem authorize_rejects_wrong_token :
    authorize (some "sekrit") (some "Bearer wrong") = false := by decide

theorem authorize_rejects_missing_prefix :
    authorize (some "sekrit") (some "sekrit") = false := by decide

theorem authorize_rejects_no_header :
    authorize (some "sekrit") none = false := by decide

theorem authorize_rejects_empty_bearer :
    authorize (some "sekrit") (some "Bearer ") = false := by decide

end Heron.Auth
