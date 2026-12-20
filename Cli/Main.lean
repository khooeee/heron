import Cli.Query

def usage : IO Unit :=
  IO.println "usage: heron trace <trace-id> | heron traces [--service S] [--errors] [--min-duration D] [--since D] [--limit N] | heron logs [--service S] [--severity S] [--grep S] [--trace ID] [--since D] [--limit N] | heron metrics [--service S] [--metric M] [--kind K] [--since D] [--limit N] | heron history [--host H] [--since D] [--limit N] | heron slow [--service S] [--since D] [--limit N] | heron query --sql \"...\""

def main (args : List String) : IO Unit := do
  match args with
  | "trace" :: rest =>
      match rest with
      | [id] => Cli.Query.showTrace id
      | _ => usage
  | "traces" :: rest => Cli.Query.traces rest
  | "logs" :: rest => Cli.Query.logsCmd rest
  | "metrics" :: rest => Cli.Query.metricsCmd rest
  | "slow" :: rest => Cli.Query.slow rest
  | "history" :: rest => Cli.Query.historyCmd rest
  | "query" :: rest => Cli.Query.sqlCmd rest
  | _ => usage
