// A net a name declares by its use is declared there: each later use
// goes to the first, in a header or a macro's argument too, and in a
// generate block to the block's own.
`define PASS(name) name

interface implicit_if (input logic clk);
  logic valid;
endinterface

module implicit_sub (input logic d_i, output logic q_o);
  assign q_o = d_i;
endmodule

module implicit_top (input logic d_i, output logic q_o);
  implicit_sub u_conn (.d_i(d_i), .q_o(linked));
//                                     ^
`include "implicit.svh"
  assign driven = linked;
//       ^        ^
  implicit_sub u_macro (.d_i(driven), .q_o(`PASS(passed)));
//                                               ^
  implicit_if bus (.clk(passed));
//                      ^
  assign bus.valid = from_header;
//                   ^
  assign {carry, sum[0]} = {passed, linked};
//        ^      ^
  implicit_sub u_pos (carry, q_o);
//                    ^
  for (genvar i = 0; i < 2; i++) begin : g_lane
    implicit_sub u_lane (.d_i(sum), .q_o(lane));
//                            ^          ^
    assign lane_q = lane;
//                  ^
  end
endmodule
