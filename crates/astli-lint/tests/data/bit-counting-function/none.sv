// No top is said to be synthesized, so whether a tool reads this as hardware
// is not known.

module top (
  input  logic [3:0] d_i,
  output logic       o
);
  assign o = $onehot(d_i);
endmodule
