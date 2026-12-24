// A constant arm makes a choice a gate, whose select the clock then
// follows, and an unconnected or a constant clock begins nowhere.
module leaf (input logic clk_i, d_i, en_i, output logic q_o);
  always_ff @(posedge clk_i) if (en_i) q_o <= d_i;
endmodule
module top (input logic clk_i, en_i, d_i, output logic [4:0] q_o);
  leaf u_and (.clk_i(en_i ? clk_i : 1'b0), .d_i, .en_i, .q_o(q_o[0]));
  leaf u_or (.clk_i(en_i ? 1'b1 : clk_i), .d_i(q_o[0]), .en_i(1'b1), .q_o(q_o[1]));
  leaf u_same (.clk_i(clk_i == 1'b0), .d_i(~q_o[1]), .en_i(1'b1), .q_o(q_o[2]));
  leaf u_tied (.clk_i(1'b1), .d_i(q_o[2]), .en_i(1'b1), .q_o(q_o[3]));
  leaf u_open (.clk_i(), .d_i(q_o[3]), .en_i(q_o[2]), .q_o(q_o[4]));
endmodule
