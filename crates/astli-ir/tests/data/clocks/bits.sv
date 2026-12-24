// Clocks and data side by side in one signal are told apart, through the
// ports of a module that only passes them on, of an array of instances and
// of a module that gives each of them out of one struct.
typedef struct packed { logic clk; logic [2:0] data; } lane_t;
module pass (input lane_t [1:0] lanes_i, output lane_t [1:0] lanes_o);
  lane_t [1:0] between;
  assign between = lanes_i;
  assign lanes_o = between;
endmodule
module bits (input logic clk_i, d_i, output logic q_o);
  always_ff @(posedge clk_i) q_o <= d_i;
endmodule
module top (
  input logic clk_a_i, clk_b_i, input logic [1:0] a_i, b_i,
  output logic [1:0] first_o, output logic second_o
);
  lane_t [1:0] in, out;
  logic [1:0] clks;
  logic b_q, first;
  assign in = {clk_b_i, b_q, b_i, clk_a_i, 1'b0, a_i};
  pass u_pass (.lanes_i(in), .lanes_o(out));
  assign clks = {out[1].clk, out[0].clk};
  bits u_bits [1:0] (.clk_i(clks), .d_i({out[0].data[0], out[1].data[2]}), .q_o(first_o));
  always_ff @(posedge clk_b_i) b_q <= second_o;
  always_ff @(posedge clk_a_i) second_o <= first;
  assign first = first_o[1];
endmodule
