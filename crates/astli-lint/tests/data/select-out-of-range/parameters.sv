// A width is the one an instance gives it: `v[3]` fits the default, but
// not the two bits `top` builds `sub` with. A connection is evaluated
// where the instance stands.
module sub #(parameter int W = 8) (input logic [W-1:0] v, output logic y);
  assign y = v[3];
endmodule

module top (input logic [1:0] v, output logic y, output logic z);
  sub #(.W(2)) u_sub (.v(v), .y(y));
  sub #(.W(1)) u_bit (.v(v[2]), .y(z));
endmodule
