import Lake
open Lake DSL

package heron

require «lean-grpc» from git "https://github.com/RileyBetts/lean-grpc.git" @ "v1.3.0"
require protobuf from git "https://github.com/Lean-zh/protobuf.git" @ "v0.4.0"

lean_lib Heron

@[default_target]
lean_exe heron where
  root := `Main

lean_exe «heron-test» where
  root := `Test.Main
