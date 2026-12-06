// A shift by a constant at least as wide as what its operand is computed at:
// the wider of the target and the expression, carried into the operands of
// arithmetic, a conditional's arms and a comparison's sides. A shift in a
// concatenation is computed at its own width, which is not sized here.
module top (
  input  logic [3:0]        a,
  input  logic signed [7:0] s,
  output logic [7:0]        y,
  output logic [15:0]       w,
  output logic [7:0]        z
);
  logic [3:0] n;
  int i;
  longint l;

  always_comb begin
    y = a << 9;
    y = a << 8;
    y = a << 7;
    w = a << 9;
    y = s >>> 8;
    y = s >> 7;
    y = 8'd1 + (a << 8);
    y = z[0] ? a >> 8 : a;
    z[0] = (a << 4) == n;
    z[1] = (a << 4) == w;
    n = a;
    n <<= 4;
    n >>= 3;
    i = 1 << 32;
    l = 1 << 32;
    w = {a << 4, a << 4};
  end
endmodule
