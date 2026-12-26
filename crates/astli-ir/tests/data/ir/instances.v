// no top
// 19:3: astli does not lower a gate to hardware
// 16:20: astli does not lower a target that an index picks outside a process to hardware
// 17:42: astli does not lower this connection to hardware
// 18:11: what `missing` is, is not known
// 23:28: astli does not lower this connection to hardware

module child (
  input wire a,
  input wire [3:0] b,
  output wire [3:0] y,
  inout wire p
);
endmodule

module bound (
  input wire a
);
endmodule
