// Where a clock is made, each once however many registers it reaches: a
// gate, a mux, a divider. A copy, an inverter and a port only carry one on,
// and the enable of a latch is no clock. What a process that is not lowered
// makes is not known.
module gating_cell (
  input  logic clk_i,
  input  logic en_i,
  output logic clk_o
);
  logic en_q;
  always_latch if (!clk_i) en_q = en_i;
  assign clk_o = clk_i & en_q;
endmodule

module flop (
  input  logic clk_i,
  input  logic d_i,
  output logic q_o
);
  always_ff @(posedge clk_i) q_o <= d_i;
endmodule

module top (
  input  logic       clk_i,
  input  logic       other_i,
  input  logic       en_i,
  input  logic       d_i,
  output logic [8:0] q_o,
  output logic       latch_o
);
  localparam bit Always = 1'b1;
  logic half_q, chosen, inverted, looped, gated[2];

  flop u_plain (.clk_i, .d_i, .q_o(q_o[0]));
  assign inverted = ~clk_i;
  flop u_inverted (.clk_i(inverted), .d_i, .q_o(q_o[1]));
  flop u_kept (.clk_i(clk_i & Always), .d_i, .q_o(q_o[2]));

  for (genvar i = 0; i < 2; i++) begin : gen_gated
    gating_cell u_gate (.clk_i, .en_i, .clk_o(gated[i]));
    flop u_flop (.clk_i(gated[i]), .d_i, .q_o(q_o[3 + i]));
  end
  flop u_port (.clk_i(clk_i | en_i), .d_i, .q_o(q_o[5]));
  assign chosen = en_i ? other_i : clk_i;
  flop u_chosen (.clk_i(chosen), .d_i, .q_o(q_o[6]));
  always_ff @(posedge clk_i) half_q <= ~half_q;
  flop u_half (.clk_i(half_q), .d_i, .q_o(q_o[7]));

  always_comb begin
    looped = clk_i;
    while (looped && en_i) looped = other_i;
  end
  flop u_looped (.clk_i(looped), .d_i, .q_o(q_o[8]));
  always_latch if (en_i & d_i) latch_o = d_i;
endmodule
