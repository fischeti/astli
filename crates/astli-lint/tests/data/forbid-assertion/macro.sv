// A project's own assertion macro is the way assertions are meant to be
// written: neither its definition nor an assertion passed to a macro is
// reported, since the tree keeps both as text.
`define ASSERT(name, prop) \
  name: assert property (@(posedge clk_i) prop) else $error(`"name`");

`define WRAP(stmt) stmt

module macro (
  input logic clk_i,
  input logic a_i
);
  `ASSERT(a_high, a_i)
  `WRAP(assert property (@(posedge clk_i) a_i);)
endmodule
