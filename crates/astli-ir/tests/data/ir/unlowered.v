// no top
// 27:10: this `assign` is not lowered
// 28:10: this `assign` is not lowered
// 29:10: this `assign` is not lowered
// 38:8: what `a` of `u_leaf` is connected to is not lowered

module leaf (
  input wire [7:0] a,
  output wire [7:0] y
);
  assign y = a;
endmodule
