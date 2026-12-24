// A loop of logic, through two modules, and two registers that clock each
// other, whose clock begins nowhere: each ends.
module half (input logic a_i, b_i, output logic y_o);
  assign y_o = a_i | b_i;
endmodule
module top (input logic clk_i, d_i, output logic q_o, a_o, b_o);
  logic there, back, start_q;
  half u_there (.a_i(back), .b_i(start_q), .y_o(there));
  half u_back (.a_i(there), .b_i(1'b0), .y_o(back));
  always_ff @(posedge clk_i) start_q <= d_i;
  always_ff @(posedge clk_i) q_o <= back;
  always_ff @(posedge b_o) a_o <= d_i;
  always_ff @(posedge a_o) b_o <= d_i;
endmodule
