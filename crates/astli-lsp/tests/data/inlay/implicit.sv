// A net a name declares by its use, connected by position, by name or
// through a macro, in a generate block too, is hinted as a declared one.
`define PASS(name) name

interface bus_if (input logic clk);
  logic valid;
endinterface

module sub (input logic d_i, output logic q_o);
  assign q_o = d_i;
endmodule

module top (input logic d_i, output logic q_o);
  sub u_conn (.d_i(d_i), .q_o(linked));
  assign driven = linked;
  sub u_macro (.d_i(driven), .q_o(`PASS(passed)));
  bus_if bus (.clk(passed));
  assign bus.valid = linked;
  assign {carry, sum[0]} = {passed, linked};
  sub u_pos (carry, q_o);
  for (genvar i = 0; i < 2; i++) begin : g_lane
    sub u_lane (.d_i(sum), .q_o(lane));
    assign lane_q = lane;
  end
endmodule
