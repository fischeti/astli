module top (
  input wire [3:0] d,
  output wire [3:0] q
);
  stage u_a (
    .d(d),
    .q(q)
  );
endmodule

// no stage
// 19:51: astli does not lower a target that an index picks outside a process to hardware

module monitor (
  input wire [1:0] data,
  output wire [1:0] seen
);
  assign seen = data;
endmodule
