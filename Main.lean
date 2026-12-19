import Heron.Server
import Heron.Http
import Heron.ClickHouse
import Heron.Query

def usage : IO Unit :=
  IO.println "usage: heron serve [--port 4317] [--http-port 4318] | heron trace <trace-id> | heron traces [--service S] [--errors] [--min-duration D] [--since D] [--limit N] | heron logs [--service S] [--severity S] [--grep S] [--trace ID] [--since D] [--limit N] | heron metrics [--service S] [--metric M] [--kind K] [--since D] [--limit N] | heron slow [--service S] [--since D] [--limit N] | heron query --sql \"...\""

def serveArgs (args : List String) : IO Unit := do
  let rec loop (grpcPort httpPort : UInt16) (rest : List String) : IO Unit := do
    match rest with
    | [] => do
        Heron.ClickHouse.migrate
        if httpPort != 0 then
          let _ ← IO.asTask (Heron.Http.serve httpPort)
        Heron.Server.serve grpcPort
    | "--port" :: v :: more =>
        match v.toNat? with
        | some n => loop n.toUInt16 httpPort more
        | none => usage
    | "--http-port" :: v :: more =>
        match v.toNat? with
        | some n => loop grpcPort n.toUInt16 more
        | none => usage
    | _ :: more => loop grpcPort httpPort more
  loop 4317 4318 args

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
  | "query" :: rest => Heron.Query.sqlCmd rest
  | _ => usage
