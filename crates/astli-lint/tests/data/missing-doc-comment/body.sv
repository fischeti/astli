// Without a parameter port list, a body `parameter` can be overridden; a
// `localparam` never can.
/// A module without a parameter port list.
module body;
  /// Documented.
  parameter int A = 1;
  parameter int B = 2, C = 3;
  /// One declaration of several names documents each of them.
  parameter int D = 4, E = 5;
  localparam int L = 4;
`ifdef X
  parameter int Conditional = 5;
`endif
  if (1) begin : g
    parameter int InBlock = 6;
  end
endmodule

/// With one, a body `parameter` is local.
module listed #(
  /// Documented.
  parameter int P = 1
);
  parameter int Q = 2;
endmodule
