// A reset through a synchronizer and one gated by software, beside the pin
// itself, each in a module that only passes it on. A word that resets to a
// mix of bits asserts what follows each by that bit's own.
module synchronize (input logic clk_i, rst_ni, output logic rst_no);
  logic [1:0] stages, next;
  assign next = {stages[0], 1'b1};
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) stages <= '0; else stages <= next;
  assign rst_no = stages[1];
endmodule
module unit (input logic clk_i, rst_ni, d_i, output logic q_o);
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) q_o <= '0; else q_o <= d_i;
endmodule
module top (input logic clk_i, rst_ni, d_i, hold_i, output logic [3:0] q_o);
  logic synced, hold_q, gated;
  logic [1:0] on_q;
  synchronize u_sync (.clk_i, .rst_ni, .rst_no(synced));
  always_ff @(posedge clk_i) hold_q <= hold_i;
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) on_q <= 2'b10; else on_q <= 2'b01;
  assign gated = synced & ~hold_q;
  unit u_pin (.clk_i, .rst_ni, .d_i, .q_o(q_o[0]));
  unit u_synced (.clk_i, .rst_ni(synced), .d_i(q_o[0]), .q_o(q_o[1]));
  unit u_gated (.clk_i, .rst_ni(gated), .d_i(q_o[1]), .q_o(q_o[2]));
  unit u_mixed (.clk_i, .rst_ni(on_q[0]), .d_i(q_o[2]), .q_o(q_o[3]));
endmodule
