import Protobuf

open Protobuf Encoding Notation

-- Generate the wire types directly from the upstream OTLP schema.
#load_proto_dir "proto"
