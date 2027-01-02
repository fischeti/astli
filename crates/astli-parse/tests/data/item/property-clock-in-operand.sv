// A clock that is the operand of a sequence takes the rest of the sequence,
// so `|->` after it applies to the whole sequence; one in a property, as
// after `not`, `and` or `|->`, takes all that follows.
module m;
  assert property (@(posedge clk) a ##1 @(posedge clk2) b |-> c);
  assert property (@(posedge clk) a |-> @(posedge clk2) b ##1 c);
  assert property (@(posedge clk) a |-> @(posedge clk2) b |-> c);
  assert property (@(posedge clk) a |-> b);
  assert property (@(posedge clk) a ##1 @(posedge clk2) b ##1 c |-> d);
  assert property (@(posedge clk) a ##1 @(posedge clk2) b or c);
  assert property (@(posedge clk) a and @(posedge clk2) b or c);
  assert property (@(posedge clk) not @(posedge clk2) a |-> b);
endmodule
