// What the list does not reach: the assertions of a `program`, and the
// labels of a named block in a procedure, which it lists without the label.
program automatic prog (input logic clk, a);
  in_prog: assert property (@(posedge clk) a);
endprogram

module top (input logic clk, a);
  prog i_prog (.*);
  always @(posedge clk) begin : named
    in_block: assert property (a);
  end
endmodule
