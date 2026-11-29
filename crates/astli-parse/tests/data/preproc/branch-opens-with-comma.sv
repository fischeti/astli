// A branch among connections may open with the comma that ends the one
// before the region, which leaves no empty connection before it.
module m;
  x #(
    .A(1)
`ifndef SYNTHESIS
    , .B(2)
`endif
  ) u ();
endmodule
