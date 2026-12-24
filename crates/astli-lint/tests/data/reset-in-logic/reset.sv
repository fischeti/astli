// A reset is what a register takes as its asynchronous reset, whatever its
// name, followed through ports, copies and inverters to each module that is
// given it. Logic may not read one, gate one or drive one, an enable may not
// win over one, nor may one enable a register it does not reset.
module flop (
  input  logic clk_i,
  input  logic rst_ni,
  input  logic d_i,
  output logic q_o,
  output logic beside_o
);
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) q_o <= 1'b0;
    else begin
      q_o <= d_i;
      beside_o <= d_i;
    end
  end
endmodule

// It has no register, and is given a reset all the same.
module gate (
  input  logic arst_n,
  input  logic a_i,
  output logic y_o
);
  assign y_o = a_i & arst_n;
endmodule

module top (
  input  logic       clk_i,
  input  logic       por_ni,
  input  logic       clear_i,
  input  logic       soft_i,
  input  logic       d_i,
  output logic       ready_o,
  output logic       comb_o,
  output logic       folded_o,
  output logic       wide_o,
  output logic       late_o,
  output logic [4:0] q_o,
  output logic [3:0] beside_o
);
  logic local_n, gated_n, soft_n;
  assign local_n = por_ni;
  assign ready_o = d_i && local_n;
  always_comb begin
    comb_o = d_i;
    if (!por_ni) comb_o = 1'b0;
  end
  always_ff @(posedge clk_i) begin
    if (!por_ni || clear_i) folded_o <= 1'b0;
    else folded_o <= d_i;
  end
  always_ff @(posedge clk_i) begin
    if (soft_i) late_o <= d_i;
    else if (!por_ni) late_o <= 1'b0;
  end
  assign wide_o = {d_i, por_ni} == 2'b01;

  flop u_flop (.clk_i, .rst_ni(local_n), .d_i, .q_o(q_o[0]), .beside_o(beside_o[0]));
  flop u_port (.clk_i, .rst_ni(por_ni & ~clear_i), .d_i, .q_o(q_o[1]), .beside_o(beside_o[1]));
  assign gated_n = por_ni & ~clear_i;
  flop u_gated (.clk_i, .rst_ni(gated_n), .d_i, .q_o(q_o[2]), .beside_o(beside_o[2]));
  // Neither is a reset elsewhere.
  assign soft_n = ~(soft_i | clear_i);
  flop u_soft (.clk_i, .rst_ni(soft_n), .d_i, .q_o(q_o[3]), .beside_o(beside_o[3]));
  gate u_gate (.arst_n(por_ni), .a_i(d_i), .y_o(q_o[4]));
endmodule
