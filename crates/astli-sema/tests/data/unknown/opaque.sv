// A region not lowered says what it stands for and where: a port that joins
// two internal ports, an explicit port with no internal symbol, a nettype.
// What is computed from one leads back to it.
module unsupported_ports (a, b, .p({y, z}), .q());
  input a, b;
  output y, z;
  assign y = a;
  assign z = b;
endmodule

module uses_nettype;
  nettype logic [3:0] wide_t;
  typedef struct packed {
    wide_t a;
    logic b;
  } pair_t;
  localparam int W = $bits(pair_t);
  localparam int V = W + 1;
endmodule
