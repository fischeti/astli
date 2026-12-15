// Nothing is allowed unless the project says so, in any branch that names
// a macro, but `else names none.
module none;
`ifdef SYNTHESIS
  logic a;
`elsif VERILATOR
  logic b;
`else
  logic c;
`endif
`ifndef ASSERTS_OFF
  logic d;
`endif
endmodule
