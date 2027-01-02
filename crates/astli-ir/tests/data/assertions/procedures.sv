// An assertion in a procedure is queued each time the procedure reaches it,
// and is a static assertion only where that is all the same (16.14.6): an
// `always` with no event that holds the assertion, or one with a single edge
// as its only timing control, where the assertion is clocked by that edge,
// written or inferred. The rest is not read, and says why: `initial`,
// `final`, `always_comb`, another clock, an event that is not one edge, more
// timing controls, an assertion under a condition or in the `else` of an
// immediate one. An event whose clock the procedure uses elsewhere is no
// clock that is inferred.
module top (input logic clk, clk2, rst_n, en, a, b);
  logic q;

  always assert property (@(posedge clk) a);
  always @(posedge clk) assert property (@(posedge clk) a);
  always @(posedge clk) begin q <= a; assert property (b); end
  always_ff @(posedge clk) assert property (b);

  always @(negedge clk) assert property (@(posedge clk2) a);
  always @(negedge clk) assert property (@(posedge clk) a);
  initial assert property (@(posedge clk) a);
  always_comb assert property (@(posedge clk) a);

  always @(posedge clk or negedge rst_n) assert property (b);
  always @(posedge clk iff en) assert property (b);
  always @(clk) assert property (b);

  always @(posedge clk) begin @(posedge clk2); assert property (b); end
  always @(posedge clk) begin #1; assert property (b); end

  always @(posedge clk) begin q <= clk; assert property (b); end
  always @(posedge clk) begin q <= clk; assert property (@(posedge clk) b); end

  always @(posedge clk) if (en) assert property (b);
  always @(posedge clk) assert (a) else assert property (b);
endmodule
