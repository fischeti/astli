// no top
// 23:3: astli does not lower a gate to hardware
// 20:20: astli does not lower a target that an index picks outside a process to hardware
// 21:42: astli does not lower this connection to hardware
// 22:11: what `missing` is, is not known
// 29:28: astli does not lower this connection to hardware

module child (
  input wire a,
  input wire [3:0] b,
  output wire [3:0] y,
  inout wire p
);
endmodule

module given (
  input wire [1:0] c
);
endmodule

module bound (
  input wire a
);
endmodule
