// A conditional in a macro body or argument is evaluated where the macro
// is used, and the name it tests may be pasted from an argument, so it is
// left alone.
`define ASSERT(name, prop) \
`ifdef ASSERTS_ON \
  name: assert property (prop); \
`endif

`define WITH(suffix) \
`ifdef FEATURE_``suffix \
  logic feature_``suffix; \
`endif

module macro;
  logic a;
  `ASSERT(a_set, a)
  `WITH(A)
endmodule
