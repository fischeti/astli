// A clock through a gate, a divider, an inverter and a mux, each a module
// of its own, to registers in the module that instantiates them.
module gate (input logic clk_i, en_i, test_i, output logic clk_o);
  logic en_q, open, en;
  assign open = ~clk_i;
  assign en = en_i | test_i;
  always_latch if (open) en_q = en;
  assign clk_o = clk_i & en_q;
endmodule
module divide (input logic clk_i, rst_ni, output logic clk_o);
  logic next;
  assign next = ~clk_o;
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) clk_o <= '0; else clk_o <= next;
endmodule
module invert (input logic clk_i, output logic clk_o);
  assign clk_o = !clk_i;
endmodule
module mux (input logic clk0_i, clk1_i, sel_i, output logic clk_o);
  assign clk_o = sel_i ? clk1_i : clk0_i;
endmodule
module top (
  input logic clk_i, ext_i, rst_ni, en_i, test_i, sel_i, d_i,
  output logic plain_o, gated_o, slow_o, late_o, either_o
);
  logic en_q, gated, slow, inverted, chosen;
  gate u_gate (.clk_i, .en_i(en_q), .test_i, .clk_o(gated));
  divide u_divide (.clk_i, .rst_ni, .clk_o(slow));
  invert u_invert (.clk_i(gated), .clk_o(inverted));
  mux u_mux (.clk0_i(clk_i), .clk1_i(ext_i), .sel_i, .clk_o(chosen));
  always_ff @(posedge clk_i) en_q <= en_i;
  always_ff @(posedge clk_i) plain_o <= d_i;
  always_ff @(posedge gated) gated_o <= plain_o;
  always_ff @(posedge slow) slow_o <= gated_o;
  always_ff @(posedge inverted) late_o <= slow_o;
  always_ff @(posedge chosen) either_o <= late_o;
endmodule
