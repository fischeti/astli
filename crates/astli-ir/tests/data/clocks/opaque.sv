// What is not lowered depends on all it reads, and is an origin besides: a
// PLL's two clocks are not one. So is a signal only a testbench drives.
// Where something else drives a signal, an unknown instance does not.
extern module pll (input logic ref_i, output logic fast_o, slow_o);
module leaf (input logic clk_i, d_i, output logic q_o);
  always_ff @(posedge clk_i) q_o <= d_i;
endmodule
module top (input logic ref_i, d_i, output logic [3:0] q_o);
  logic fast, slow, bench, made, held;
  pll u_pll (.ref_i, .fast_o(fast), .slow_o(slow));
  vendor_buffer u_buffer (.I(fast), .O(made));
  initial forever #5 bench = ~bench;
  always @(ref_i) fork held = q_o[0]; join
  leaf u_fast (.clk_i(fast), .d_i, .q_o(q_o[0]));
  leaf u_slow (.clk_i(slow), .d_i(held), .q_o(q_o[1]));
  leaf u_made (.clk_i(made), .d_i(q_o[1]), .q_o(q_o[2]));
  leaf u_bench (.clk_i(bench), .d_i(q_o[2]), .q_o(q_o[3]));
endmodule
