// What a sample is declared with where that is read, and where it is not; the
// module's `default disable iff` and the one of a module declared in it
// (16.15); a `disable iff` with a sampled value function, which has no clock
// to sample by; and a test for `x`, which a graph of two states cannot make.
module top (input logic clk, rst, a);
  logic [3:0] arr [2] = '{default: 4'd1};
  logic [3:0] word = 4'd6;
  logic copy = a;

  default disable iff (rst);

  module inner (input logic clk, c);
    a_inner: assert property (@(posedge clk) c);
  endmodule
  inner i_inner (.clk, .c(a));

  assert property (@(posedge clk) $past(arr[0]) == 4'd1);
  assert property (@(posedge clk) $past(copy) == a);
  assert property (@(posedge clk) $past(word) == 4'd6);
  assert property (@(posedge clk) disable iff ($past(rst)) a);
  assert property (@(posedge clk) disable iff (rst !== 1'b0) a);
  assert property (@(posedge clk) !$isunknown(a));
  assert property (@(posedge clk) a !== 1'bx);
  assert property (@(posedge clk) word === 4'bzzzz);
  assert property (@(posedge clk) 1'bx === 1'bx);
endmodule
