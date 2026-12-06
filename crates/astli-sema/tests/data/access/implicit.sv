// A net a name declares by its use is read and driven as a declared one: a
// connection to an output drives it, to an input reads it, and a continuous
// assignment drives it, here and in a generate block, whose net is its own.
module m;
  sub u_drive (.i(a), .o(b));
  sub u_read (.i(b), .o());
  assign c = b;
  for (genvar i = 0; i < 2; i++) begin : g
    assign d = c;
    sub u_inner (.i(d), .o(e));
  end
endmodule

module sub (input logic i, output logic o);
endmodule
