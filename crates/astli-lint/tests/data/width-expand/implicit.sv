// A net a name declares by its use is one bit wide, which a wider input
// extends.
module sub (input logic [7:0] a_i, output logic [7:0] y_o);
  assign y_o = a_i;
endmodule

module top (output logic [7:0] y_o);
  sub u_sub (.a_i(narrow), .y_o(y_o));
  assign narrow = 1'b1;
endmodule
