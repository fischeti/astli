// A constant outside what the other operand's width holds, signed if both
// are: which way the result goes depends on the operator and the side. An
// unsigned comparison zero-extends a negative constant and reads its bits,
// which an operand as wide may hold, as `-6'sd60` is 4. An expression of
// operators may carry past its own width, and a constant with an `x` is
// compared bit by bit.
module top #(parameter int Big = 300) (
  input  logic [3:0]        a,
  input  logic signed [3:0] s,
  input  logic [31:0]       w,
  input  logic [63:0]       d,
  output logic [15:0]       y,
  output logic [7:0]        z
);
  always_comb begin
    y[0] = a == 16;
    y[1] = a != 16;
    y[2] = a < 16;
    y[3] = a >= 16;
    y[4] = 16 > a;
    y[5] = s == -9;
    y[6] = s > -9;
    y[7] = s < 8;
    y[8] = a == -1;
    y[9] = a[1:0] == 3'd4;
    y[10] = {a, a} == Big;
    z[0] = a == 15;
    z[1] = s == -8;
    z[2] = s == 7;
    z[3] = w == -1;
    z[4] = d == -1;
    z[5] = a + 1 == 16;
    z[6] = a === 5'bx0000;
    z[7] = s == 4'hf;
    y[11] = a == -6'sd60;
  end
endmodule
