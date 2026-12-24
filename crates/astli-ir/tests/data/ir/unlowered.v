// no top
// 28:10: this `assign` is not lowered
// 29:10: this `assign` is not lowered

module leaf (
  input wire [7:0] a,
  output wire [7:0] y
);
  assign y = a;
endmodule
