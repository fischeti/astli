// A net a name declares by its use is one bit wide, which a wider output
// is truncated to.
module sub (input logic [7:0] a_i, output logic [7:0] y_o);
  assign y_o = a_i;
endmodule

module top (input logic [7:0] a_i, output logic y_o);
  sub u_sub (.a_i(a_i), .y_o(narrow));
  assign y_o = narrow;
endmodule
