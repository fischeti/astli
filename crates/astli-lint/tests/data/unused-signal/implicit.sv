// A net a name declares by its use is read as a declared one is: one only
// an output drives is never read.
module sub (input logic d_i, output logic q_o);
  assign q_o = d_i;
endmodule

module top (input logic d_i);
  sub u_spare (.d_i(d_i), .q_o(spare));
  sub u_drive (.d_i(d_i), .q_o(linked));
  sub u_linked (.d_i(linked), .q_o(unused_q));
endmodule
