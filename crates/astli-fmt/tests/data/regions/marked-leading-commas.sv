// In an optional list tail, headings start after the branch's leading comma.
module optional_bus #(
  parameter int Width = 8
`ifdef HAS_DEBUG
  ,
  // > Debug configuration
    // > Trace
  parameter int Depth = 2,
  parameter bit Overflow = 1'b0
`elsif HAS_TEST
  // > Test configuration
  ,
    // > Scan
  parameter int Chains = 1
`endif
) (
  input logic clk_i
`ifdef HAS_DEBUG // Optional tracing ports.
  ,
  // > Debug
    // > Trace
    // Both signals use clk_i.
  input logic trace_en_i,
  output logic trace_o,
    // > Counters
  output logic count_o
`elsif HAS_TEST
  // > Test
  , input logic scan_i
`else
  ,
  // > Status
  output logic idle_o
`endif
  , output logic ready_o
);
endmodule
