// A clock within a property clocks what follows it, up to the end of the
// parentheses it stands in (16.13.3), which the tree does not tell: an
// operand after one with another clock is not read, unless it writes its own.
// The clock that holds already changes nothing.
module top (input logic clk, clk2, a, b, c);
  assert property (@(posedge clk) a ##1 @(posedge clk2) b |-> $past(c));
  assert property (@(posedge clk) (a ##1 @(posedge clk2) b) |-> $past(c));
  assert property (@(posedge clk) a ##1 @(posedge clk2) b |-> @(posedge clk) $past(c));
  assert property (@(posedge clk) a ##1 @(posedge clk) b |-> $past(c));
  assert property (@(posedge clk) a |=> @(posedge clk2) b ##1 $past(c));
  assert property (@(posedge clk) (@(negedge clk) a) and b);
endmodule
