// Of two tops only one is synthesized: a testbench may count as it likes,
// and what both build is reported.
// synthesized: top

module shared (
  input  logic [3:0] d_i,
  output logic       o
);
  assign o = $onehot(d_i);
endmodule

module model (
  input  logic [3:0] d_i,
  output logic       o
);
  assign o = $onehot0(d_i);
endmodule

module top (
  input  logic [3:0] d_i,
  output logic       o
);
  shared u_shared (.d_i, .o);
endmodule

module tb;
  logic [3:0] d;
  logic a, b, c;
  assign c = $countones(d) > 2;
  shared u_shared (.d_i(d), .o(a));
  model u_model (.d_i(d), .o(b));
endmodule
