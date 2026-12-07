// A net a name declares by its use is driven as a declared one is: one
// only connected to an input is read and never written, as a misspelling
// makes it.
module sub (input logic d_i, output logic q_o);
  assign q_o = d_i;
endmodule

module top (input logic [1:0] data_i, output logic q_o);
  sub u_sub (.d_i(dat_i), .q_o(q_o));
  // Driven by an output, or assigned continuously, and read.
  sub u_drive (.d_i(data_i[0]), .q_o(linked));
  sub u_linked (.d_i(linked), .q_o());
  assign assigned = data_i[1];
  sub u_assigned (.d_i(assigned), .q_o());
endmodule
