// option: allow SYNTHESIS
// Each name in an expression is a macro of its own, reported where it is
// written.
`define LOCAL
module expression;
`ifdef (SYNTHESIS && !FPGA)
  logic asic;
`elsif ((LOCAL || SIM) -> VERILATOR)
  logic sim;
`endif
`ifndef (SYNTHESIS)
  logic other;
`endif
endmodule
