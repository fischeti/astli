// A name nothing declares, connected to a port or assigned continuously,
// declares a net where it is first used, however it is driven: a name
// connected alone or in an expression, a target or a part of one, and in
// a generate block a net of the block's own.
module sub (input logic [7:0] d_i, output logic q_o);
  assign q_o = d_i[0];
endmodule

module top (input logic [7:0] data_i, output logic q_o);
  sub u_sub (.d_i(dat_i), .q_o(q_o));
  sub u_expr (.d_i(data_i & mask), .q_o(linked));
  assign driven = linked;
  assign {carry, sum[3:0]} = data_i[4:0];
  for (genvar i = 0; i < 2; i++) begin : g_lane
    sub u_lane (.d_i(data_i), .q_o(lane));
  end
endmodule
