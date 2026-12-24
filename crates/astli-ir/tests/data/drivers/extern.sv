// A definition declared only by `extern` builds as a leaf: its outputs
// drive what they connect.
extern module macro #(parameter int W = 8)
  (input logic clk, output logic [W-1:0] q);

module top (input logic clk);
  logic [7:0] q, half;
  macro u_a (.clk, .q);
  macro u_b (.clk, .q);
  macro #(.W(4)) u_low (.clk, .q(half[3:0]));
  macro #(.W(4)) u_high (.clk, .q(half[7:4]));
endmodule
