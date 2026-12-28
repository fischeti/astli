// The `)` far below closes the call, so the `ifdef between them is one of its
// arguments and opens no region, though an expression starts there.
module m;
`ifdef S
  `LOG(
`endif
  assign x =
`ifdef A
    f(b);
`endif
);
endmodule
