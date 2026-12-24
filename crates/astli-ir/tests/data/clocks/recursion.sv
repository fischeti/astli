// A module that holds itself is not known below itself.
module top (input logic clk_i, d_i, output logic q_o);
  logic inner;
  top u_top (.clk_i, .d_i, .q_o(inner));
  always_ff @(posedge clk_i) q_o <= inner;
endmodule
