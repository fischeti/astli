// A branching directive stays at the margin and ends the fold before it.
module m (
// Ports
`ifdef CONFIG
// Configured
input logic a,
`else
input logic [3:0] a,
`endif
output logic b
);
// Body
`ifdef CONFIG
logic [31:0] wide;
`else
logic narrow;
`endif
`define TEXT \
  // Inside a continued directive
logic after_define;
endmodule

module in_branches;
`ifdef CONFIG
  // Configured data
    logic [31:0] wide;
`else
  // Fallback data
    logic narrow;
`endif
  logic outside;
endmodule

module implicit_before_directive;
  // Declarations before the conditional
    logic outside;
    `ifdef CONFIG
  logic wide;
    `else
  logic narrow;
    `endif
endmodule
