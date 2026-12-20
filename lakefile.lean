import Lake
open Lake DSL

package heron

require «lean-grpc» from git "https://github.com/RileyBetts/lean-grpc.git" @ "v1.3.0"
require protobuf from git "https://github.com/Lean-zh/protobuf.git" @ "v0.4.0"

lean_lib Heron
lean_lib Ingest
lean_lib Cli
lean_lib Mcp

@[default_target]
lean_exe «heron-ingest» where
  root := `Ingest.Main

@[default_target]
lean_exe heron where
  root := `Cli.Main

@[default_target]
lean_exe «heron-mcp» where
  root := `Mcp.Main

@[default_target]
lean_exe «heron-test» where
  root := `Test.Main
