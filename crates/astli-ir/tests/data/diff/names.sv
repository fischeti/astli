// How logic is cut into signals, and what registers are called, is no
// difference.
module top (
  input  logic       clk_i,
  input  logic       rst_ni,
  input  logic       en_i,
  input  logic [7:0] a_i,
  input  logic [7:0] b_i,
  output logic [7:0] sum_o,
  output logic [3:0] count_o
);
  logic [7:0] sum_q;
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) sum_q <= '0;
    else if (en_i) sum_q <= (a_i ^ b_i) + 8'd1;
  assign sum_o = sum_q;
  always_ff @(posedge clk_i) if (en_i) count_o <= count_o + 4'd1;
endmodule
// The new version.
module top (
  input  logic       clk_i,
  input  logic       rst_ni,
  input  logic       en_i,
  input  logic [7:0] a_i,
  input  logic [7:0] b_i,
  output logic [7:0] sum_o,
  output logic [3:0] count_o
);
  logic [7:0] mixed, sum_d, held;
  assign mixed = b_i ^ a_i;
  assign sum_d = en_i ? 8'd1 + mixed : held;
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) held <= '0;
    else held <= sum_d;
  assign sum_o = held;
  logic [3:0] count_q;
  always_ff @(posedge clk_i) if (en_i) count_q <= count_q + 4'd1;
  assign count_o = count_q;
endmodule
