// option: names ASSERT ASSERT_* DV_CHECK
// Each use of a macro listed or matching a pattern is reported at its name,
// in the case it is written, where a `*` stands for at least one character:
// as an item, in an expression, in another macro's argument. Its `define,
// an `ifdef on it, and its use in another macro's body are not.
`define ASSERT_KNOWN(name, sig) assert property (!$isunknown(sig));
`define MY_ASSERT(name, prop) `ASSERT_I(name, prop)

`ifdef ASSERT_KNOWN
`endif

module names (
  input logic clk_i,
  input logic a_i
);
  `ASSERT_KNOWN(a_known, a_i)
  `ASSERT(a_high, a_i)
  `MY_ASSERT(a_mine, a_i)
  `assert_lower(a_lower, a_i)
  `WRAP(`DV_CHECK(a_i))
  `DV_CHECK_EQ(a_i, 1'b1)
  logic [`ASSERT_WIDTH-1:0] w;
  `ASSERT
endmodule
