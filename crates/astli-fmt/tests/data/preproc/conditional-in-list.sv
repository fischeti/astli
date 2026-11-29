// What follows a conditional region among a list's entries starts a line of
// its own, and a comma after the region follows it as it follows an entry.
module m;
  always_comb
    case (op)
      A, B,
`ifdef EXT
      C,
`endif
      D, E: y = 1;
      default: y = 0;
    endcase
endmodule
module n (
      a
    , b
`ifdef EXT
    , c
`endif
    , d
    );
  input a, b, c;
  output d;
endmodule
module o;
  x #(
    .A ( 1 )
`ifndef SYNTHESIS
    , .Bb ( 2 )
`endif
  ) u ();
endmodule
