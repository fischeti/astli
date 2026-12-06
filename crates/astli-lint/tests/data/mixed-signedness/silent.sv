// What is not reported: a signed constant that is not negative, which
// reads the same as unsigned; a fill, which takes the other operand's
// signedness; an operation whose bits are the same either way, as wide as
// its operands and kept no wider; a loop's counter; a power of two that
// scales a count; a count, or a sum of them; an unsigned value cast to a
// wider signed type; a mask that keeps no more bits than the signed
// operand has; and what a class or a branch a constant condition rules out
// holds. An unsigned value given to a signed target as wide as it is
// reported only with `conversions`.
module t #(
  parameter int N = 4,
  parameter int unsigned M = 4,
  parameter bit Wide = 1'b0
) (
  input logic signed [7:0] a,
  input logic [7:0] b,
  input logic [15:0] w,
  input logic [2:0] size,
  output logic lt,
  output logic [7:0] q,
  output logic signed [7:0] r,
  output logic signed [15:0] y
);
  int j;
  int k;
  int queue[$];
  // An unsized decimal is signed.
  assign lt = a < 3;
  assign lt = b < N;
  assign lt = a == '1;
  assign q = a + b;
  assign q = a & 8'hf0;
  assign lt = a == b;
  // Only the low 8 bits of the sum are kept.
  assign q = a + w;
  assign lt = (1 << size) < w;
  assign lt = int'(b) < w;
  assign lt = queue.size() < w;
  assign lt = $clog2(k) + 1 < w;
  assign lt = |(a & 'h80);
  assign r = b;
  always_comb begin
    lt = 1'b0;
    for (int i = 0; i < M; i++) lt |= i < M;
    for (j = 0; j < M; j++) lt |= j < M;
    if (Wide) y = a + b;
  end
  class c;
    logic signed [7:0] f;
    logic [7:0] g;
    function logic h();
      return f < g;
    endfunction
  endclass
endmodule
