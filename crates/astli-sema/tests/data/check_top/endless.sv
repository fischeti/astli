// A tree without end is an error at the instance where the walk stops:
// one that instantiates its own definition with a new parameter each time
// is cut 128 levels down, and one that builds what it already stands
// inside, itself or through another, repeats forever.
module deeper #(parameter int D = 0) ();
  deeper #(D + 1) u_deeper ();
endmodule

module again;
  again u_again ();
endmodule

module ping;
  pong u_pong ();
endmodule

module pong;
  ping u_ping ();
endmodule

module top;
  deeper u_a ();
  again u_b ();
  ping u_c ();
endmodule
