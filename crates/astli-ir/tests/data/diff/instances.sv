// A module that became a wrapper is compared with what it wraps, and so is
// one that only logic went to. An instance that only one version has is
// told, and for the others what they are given.
module inverter (input logic a_i, output logic y_o);
  assign y_o = ~a_i;
endmodule
module counter (input logic clk_i, input logic en_i, output logic [3:0] q_o);
  logic [3:0] count_q;
  always_ff @(posedge clk_i) if (en_i) count_q <= count_q + 4'd1;
  assign q_o = count_q;
endmodule
module wrapped (input logic clk_i, input logic d_i, output logic q_o);
  logic data_q;
  always_ff @(posedge clk_i) data_q <= d_i;
  assign q_o = data_q;
endmodule
module top (
  input  logic       clk_i,
  input  logic       a_i,
  input  logic       b_i,
  output logic       not_o,
  output logic [3:0] first_o,
  output logic [3:0] second_o,
  output logic       q_o
);
  assign not_o = ~a_i;
  counter i_first (.clk_i, .en_i(a_i), .q_o(first_o));
  counter i_second (.clk_i, .en_i(a_i), .q_o(second_o));
  wrapped i_wrapped (.clk_i, .d_i(a_i), .q_o);
  sram i_macro (.addr(a_i), .old(b_i));
endmodule
// The new version.
module inverter (input logic a_i, output logic y_o);
  assign y_o = ~a_i;
endmodule
module counter (input logic clk_i, input logic en_i, output logic [3:0] q_o);
  logic [3:0] count_q;
  always_ff @(posedge clk_i) if (en_i) count_q <= count_q + 4'd1;
  assign q_o = count_q;
endmodule
module inner (input logic clk_i, input logic clr_i, input logic d_i, output logic q_o);
  logic data_q;
  always_ff @(posedge clk_i) data_q <= d_i & ~clr_i;
  assign q_o = data_q;
endmodule
module wrapped (input logic clk_i, input logic d_i, output logic q_o);
  inner i_inner (.clk_i, .clr_i(1'b0), .d_i, .q_o);
endmodule
module delay (input logic clk_i, input logic [3:0] d_i, output logic [3:0] q_o);
  logic [3:0] delay_q;
  always_ff @(posedge clk_i) delay_q <= d_i;
  assign q_o = delay_q;
endmodule
module top (
  input  logic       clk_i,
  input  logic       a_i,
  input  logic       b_i,
  output logic       not_o,
  output logic [3:0] first_o,
  output logic [3:0] second_o,
  output logic       q_o
);
  logic [3:0] second;
  inverter i_inverter (.a_i, .y_o(not_o));
  counter i_first (.clk_i, .en_i(b_i), .q_o(first_o));
  counter i_second (.clk_i, .en_i(a_i), .q_o(second));
  delay i_delay (.clk_i, .d_i(second), .q_o(second_o));
  wrapped i_wrapped (.clk_i, .d_i(a_i), .q_o);
  sram i_macro (.addr(a_i), .new_(b_i));
endmodule
