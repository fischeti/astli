// no top
// 34:21: astli does not lower a `z` to hardware

module halved (
  input wire [7:0] d,
  output wire [15:0] half
);
  assign half[15:8] = d;
  assign half[7:0] = 8'h5a;
endmodule
