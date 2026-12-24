// What a project says of its clocks: `clk_a_i` and the output of the clock
// mux are one clock, and crossings through the FIFO and the static signal are
// safe.
// clock: main clk_a_i i_mux.clk_o
// option: safe fifo* registers.config_o
module clock_mux (
  input  logic clk_i,
  input  logic test_clk_i,
  input  logic test_i,
  output logic clk_o
);
  assign clk_o = test_i ? test_clk_i : clk_i;
endmodule

module fifo_async (
  input  logic       src_clk_i,
  input  logic       dst_clk_i,
  input  logic [7:0] data_i,
  output logic [7:0] data_o
);
  logic [7:0] data_q;
  always_ff @(posedge src_clk_i) data_q <= data_i;
  always_ff @(posedge dst_clk_i) data_o <= data_q;
endmodule

module registers (
  input  logic       clk_i,
  input  logic [7:0] data_i,
  output logic [7:0] config_o,
  output logic [7:0] status_o
);
  always_ff @(posedge clk_i) config_o <= data_i;
  always_ff @(posedge clk_i) status_o <= ~data_i;
endmodule

module top (
  input  logic       clk_a_i,
  input  logic       clk_b_i,
  input  logic       test_i,
  input  logic [7:0] data_i,
  output logic [7:0] data_o,
  output logic [7:0] muxed_o
);
  logic clk_muxed;
  clock_mux i_mux (.clk_i(clk_a_i), .test_clk_i(clk_b_i), .test_i, .clk_o(clk_muxed));

  logic [7:0] config_a, status_a, data_b, config_q, status_q;
  registers i_registers (.clk_i(clk_a_i), .data_i, .config_o(config_a), .status_o(status_a));
  fifo_async i_fifo (
    .src_clk_i(clk_a_i),
    .dst_clk_i(clk_b_i),
    .data_i   (status_a),
    .data_o   (data_b)
  );

  always_ff @(posedge clk_muxed) muxed_o <= status_a;
  always_ff @(posedge clk_b_i) config_q <= config_a;
  always_ff @(posedge clk_b_i) status_q <= status_a;
  assign data_o = data_b ^ config_q ^ status_q;
endmodule
