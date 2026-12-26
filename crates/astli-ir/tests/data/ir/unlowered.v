// no top
// 28:35: astli does not lower a `z` to hardware
// 29:10: astli does not lower a target that an index picks outside a process to hardware

module leaf (
  input wire [7:0] a,
  output wire [7:0] y
);
  assign y = a;
endmodule
