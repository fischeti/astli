// What each operator computes. An operand is extended to the width and by
// the sign its context gives it, which the graph writes out, as it does the
// sign a comparison, a division or a shift goes by. An `x` a pattern or a
// case equality writes is decided here: no signal holds one.
module top (
  input logic [7:0] a, b,
  input logic signed [7:0] s,
  input logic signed [3:0] t,
  input logic [2:0] n,
  input logic c,
  output logic [8:0] sum,
  output logic signed [15:0] product,
  output logic [7:0] quotient, remainder,
  output logic signed [7:0] signed_quotient, signed_remainder,
  output logic [7:0] left, right, wide_amount,
  output logic signed [7:0] arithmetic, unsigned_context,
  output logic [5:0] compared,
  output logic [6:0] reduced,
  output logic [3:0] logical,
  output logic [7:0] chosen, constant_arm,
  output logic [4:0] matched,
  output logic [2:0] inside_set,
  output logic [3:0] counted,
  output logic [2:0] counted_as,
  output logic [7:0] squared, raised, of_three, never_raised,
  output logic signed [7:0] signed_raised, inverse
);
  localparam int Depth = 4;
  assign sum = a + b;
  assign product = s * t;
  assign quotient = a / b, remainder = a % b;
  assign signed_quotient = s / t, signed_remainder = s % t;
  assign left = a << n, right = a >> n, wide_amount = 8'd1 << {a, n};
  assign arithmetic = s >>> n;
  // A factor for each bit of the exponent that is no constant 0. To a
  // negative power only 1 and -1 are not 0.
  assign squared = a ** 2, raised = a ** n, of_three = 3 ** n, never_raised = a ** 0;
  assign signed_raised = s ** t, inverse = s ** -3;
  // One unsigned operand makes all of it unsigned.
  assign unsigned_context = (s >>> n) | a;
  assign compared = {a < b, a >= b, s <= t, s > t, a == s, a != 8'(t)};
  assign reduced = {&a, ~&a, |a, ~|a, ^a, ~^a, !a};
  assign logical = {a && b, a || c, c -> a, a <-> b};
  assign chosen = c ? s : t;
  // The arm a parameter rules out selects what there is not.
  assign constant_arm = Depth > 8 ? a[Depth+6-:2] : -b;
  assign matched = {
    a ==? 8'b1??0_xx01, a !=? 8'b0000_zzzz, a === 8'b1x00_0000, a !== 8'bx000_0000, a === b
  };
  assign inside_set = {
    a inside {8'd3, [8'd16:8'd31], 8'b1100_????}, n inside {[3'd1:3'd4], 3'd6}, s inside {-8'sd1, [-8'sd9:-8'sd5]}
  };
  assign counted = $countones(a);
  assign counted_as = {$onehot(a), $onehot0(a), $isunknown(a)};
endmodule
