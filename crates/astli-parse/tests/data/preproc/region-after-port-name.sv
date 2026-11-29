// A name a conditional region follows is a port of its own, and the region
// holds the ports after it, each with the comma before it.
module m (
      a
`ifdef EXT
    , b
`endif
    , c
    );
endmodule
