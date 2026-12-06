// A net a name declares by its use is what that use and each later one
// stand for, the first use in a header or a macro's argument too, and in
// a generate block the block's own.
`define PASS(name) name

module sub (input logic d_i, output logic q_o);
  assign q_o = d_i;
endmodule

module top (input logic d_i);
  sub u_conn (.d_i(d_i), .q_o(linked));
//                            ^
`include "implicit.svh"
  assign driven = linked;
//       ^        ^
  sub u_macro (.d_i(driven), .q_o(`PASS(passed)));
//                                      ^
  assign {carry, sum[0]} = {passed, from_header};
//        ^      ^          ^       ^
  for (genvar i = 0; i < 2; i++) begin : g_lane
    sub u_lane (.d_i(linked), .q_o(lane));
//                   ^             ^
    assign lane_q = lane;
//                  ^
  end
endmodule
