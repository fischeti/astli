// A parameter only an attribute's value names is unused all the same: no
// code reads it.
module m ();
  localparam int Depth = 3;
  (* depth = Depth *) logic x;
endmodule
