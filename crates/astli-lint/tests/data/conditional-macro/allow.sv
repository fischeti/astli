// option: allow SYNTHESIS VERILATOR *_ASSERTS_ON
// A name spelled out matches only itself; one with a `*` matches the rest.
module allow;
`ifdef SYNTHESIS
  logic synth;
`elsif VERILATOR
  logic sim;
`elsif SYNTHESIS_FAST
  logic fast;
`else
  logic other;
`endif
`ifndef PRIM_ASSERTS_ON
  logic quiet;
`endif
`ifdef MY_FEATURE
  logic feature;
`endif
endmodule
