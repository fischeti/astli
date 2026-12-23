// From a top, an instance in a generate block is what the tree makes it:
// in a block built, its definition must exist and its connections fit; in
// one never built, it is not checked; under a construct sema cannot decide,
// or in a definition no top builds, it is warned about as without a top.
// Outside a generate block, an instance of what no file declares is an error
// only in a definition a top builds, and one bound only where its target is.
module leaf (input logic a);
endmodule

module mid #(parameter bit Fast = 1, parameter int Width) ();
  if (Fast) begin : g_fast
    leaf u_built (.a(1'b0), .b(1'b1));
    absent_built u_absent ();
  end else begin : g_slow
    leaf u_never (.a(1'b0), .b(1'b1));
    absent_never u_absent ();
  end
  if (Width > 0) begin : g_unknown
    leaf u_maybe (.a(1'b0), .b(1'b1));
  end
endmodule

module unreached;
  if (1) begin : g
    leaf u_unreached (.a(1'b0), .b(1'b1));
  end
  absent_unreached u_absent ();
  bind absent_target leaf u_bound (.a(1'b0));
endmodule

bind unreached absent_bound u_bound ();
bind mid absent_bound_built u_bound ();

module top;
  mid u_mid ();
endmodule
