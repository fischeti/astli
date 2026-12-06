// An unsigned comparison with a literal 0 by `>=` or `<`, or their mirrors,
// whatever the operand holds; a signed operand is compared unsigned with an
// unsigned 0. `>` and `<=` are not decided, and a parameter that is 0 at the
// values built may be the first of several, as a base address is.
module top #(parameter int unsigned Base = 0) (
  input  logic [3:0]        a,
  input  logic signed [3:0] s,
  output logic [7:0]        y
);
  always_comb begin
    y[0] = a >= 0;
    y[1] = a < 0;
    y[2] = 0 <= a;
    y[3] = 0 > a;
    y[4] = s >= 1'b0;
    y[5] = s >= 0;
    y[6] = a > 0 || a <= 0;
    y[7] = a >= Base;
  end
endmodule
