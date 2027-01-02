// A clock that starts a property takes all of it; one that is the operand of
// a sequence operator takes the operators that bind as tightly as that
// operator, so `|->` after it applies to the whole sequence.
module m;
  assert property (@(posedge clk) a ##1 @(posedge clk2) b |-> c);
  assert property (@(posedge clk) a |-> @(posedge clk2) b ##1 c);
  assert property (@(posedge clk) a |-> @(posedge clk2) b |-> c);
  assert property (@(posedge clk) a |-> b);
endmodule
