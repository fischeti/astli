// The `)` closes the call, so the second `ifdef is one of its arguments and
// opens no region, though the value of an arm starts there.
module m;
  always_comb
    case (sel)
`ifdef A
      `ARM(
`endif
`ifdef B
      1: x = y;
`endif
    )
    endcase
endmodule
