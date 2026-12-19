import Heron.Server
import Heron.Http
import Heron.ClickHouse
import Heron.Query
import Heron.Mcp
import Heron.Duration

def usage : IO Unit :=
  IO.println "usage: heron serve [--port 4317] [--http-port 4318] [--token T] [--tls-cert F --tls-key F] [--retention D] | heron trace <trace-id> | heron traces [--service S] [--errors] [--min-duration D] [--since D] [--limit N] | heron logs [--service S] [--severity S] [--grep S] [--trace ID] [--since D] [--limit N] | heron metrics [--service S] [--metric M] [--kind K] [--since D] [--limit N] | heron history [--host H] [--since D] [--limit N] | heron slow [--service S] [--since D] [--limit N] | heron query --sql \"...\" | heron mcp"

/-- Raw `serve` flag values; env vars are applied after parsing. -/
structure ServeOpts where
  grpcPort : UInt16 := 4317
  httpPort : UInt16 := 4318
  token : Option String := none
  tlsCert : Option String := none
  tlsKey : Option String := none
  retention : Option String := none

def fail (msg : String) : IO α := do
  IO.eprintln s!"heron: {msg}"
  IO.Process.exit 1

def portArg (v : String) : IO UInt16 :=
  match v.toNat? with
  | some n => return n.toUInt16
  | none => fail s!"invalid port: {v}"

/-- Parse `serve` flags. Unknown or incomplete flags are a usage error. -/
def parseServe (args : List String) : IO ServeOpts := do
  let rec loop (opts : ServeOpts) (rest : List String) : IO ServeOpts := do
    match rest with
    | [] => return opts
    | "--port" :: v :: more => loop { opts with grpcPort := ← portArg v } more
    | "--http-port" :: v :: more => loop { opts with httpPort := ← portArg v } more
    | "--token" :: v :: more => loop { opts with token := some v } more
    | "--tls-cert" :: v :: more => loop { opts with tlsCert := some v } more
    | "--tls-key" :: v :: more => loop { opts with tlsKey := some v } more
    | "--retention" :: v :: more => loop { opts with retention := some v } more
    | _ => do usage; fail "unknown serve argument"
  loop {} args

/-- `HERON_TOKEN`/`HERON_RETENTION` fill in whatever the flags left unset. -/
def withEnv (opts : ServeOpts) : IO ServeOpts := do
  let envToken := (← IO.getEnv "HERON_TOKEN").bind fun t =>
    if t.isEmpty then none else some t
  let envRetention ← IO.getEnv "HERON_RETENTION"
  let token := match opts.token with
    | some t => some t
    | none => envToken
  let retention := match opts.retention with
    | some r => some r
    | none => envRetention
  return { opts with token, retention }

/-- A token must be one non-empty word, like the Rust server requires. -/
def validToken (token : String) : Bool :=
  !token.isEmpty && token.toList.all fun c => !c.isWhitespace

/-- Resolve flags and env into the validated serve configuration. -/
def serveConfig (opts : ServeOpts) : IO (Option String × Option (System.FilePath × System.FilePath) × Nat) := do
  let opts ← withEnv opts
  match opts.token with
  | some t =>
    if !validToken t then fail "token must be one non-empty word" else pure ()
  | none => pure ()
  let tls ← match opts.tlsCert, opts.tlsKey with
    | some cert, some key => pure (some ((cert : System.FilePath), (key : System.FilePath)))
    | none, none => pure none
    | _, _ => fail "tls cert and key are set together"
  let retentionText := opts.retention.getD "7d"
  let secs ← match Heron.Duration.parse retentionText with
    | some nanos =>
      let secs := nanos / 1_000_000_000
      if secs == 0 then fail s!"retention too small: {retentionText}" else pure secs
    | none => fail s!"invalid retention: {retentionText}"
  return (opts.token, tls, secs)

def serveArgs (args : List String) : IO Unit := do
  let opts ← parseServe args
  let (token, tls, retentionSecs) ← serveConfig opts
  Heron.ClickHouse.migrate retentionSecs
  if opts.httpPort != 0 then
    let _ ← IO.asTask (Heron.Http.serve opts.httpPort token)
  Heron.Server.serve opts.grpcPort token tls

def main (args : List String) : IO Unit := do
  match args with
  | [] => serveArgs []
  | "serve" :: rest => serveArgs rest
  | "trace" :: rest =>
      match rest with
      | [id] => Heron.Query.showTrace id
      | _ => usage
  | "traces" :: rest => Heron.Query.traces rest
  | "logs" :: rest => Heron.Query.logsCmd rest
  | "metrics" :: rest => Heron.Query.metricsCmd rest
  | "slow" :: rest => Heron.Query.slow rest
  | "history" :: rest => Heron.Query.historyCmd rest
  | "query" :: rest => Heron.Query.sqlCmd rest
  | "mcp" :: _ => Heron.Mcp.serve
  | _ => usage
