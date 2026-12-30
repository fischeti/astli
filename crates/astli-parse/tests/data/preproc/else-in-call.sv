// The arguments of each call run over the `else, which is text among them, so
// the `ifdef opens no region. After a line continuation the arguments are
// parsed as code, where the `include is no directive to wait for.
module m;
`ifdef FAST
  `CHECK({
`else
  ) union {
    `include
  })
`endif
`ifdef FAST
  `CHECK \
({
`else
  ) enum {
    `include
  })
`endif
endmodule
