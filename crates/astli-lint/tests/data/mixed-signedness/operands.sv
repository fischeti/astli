// A signed operand of an unsigned one is read as unsigned: compared or
// divided as one, or extended with zeros where its sign would extend it,
// to the other operand's width or to what the operation is given to.
module t (
  input logic signed [7:0] a,
  input logic [7:0] b,
  input logic [15:0] w,
  input logic s,
  output logic lt,
  output logic [7:0] q,
  output logic signed [15:0] y
);
  // -1 < 0 is false: both are read as unsigned.
  assign lt = a < b;
  // A sized literal is unsigned.
  assign lt = a < 8'd3;
  // A negative constant is no less negative for being one.
  assign lt = b > -1;
  assign q = a / b;
  assign lt = a == w;
  // The sign extension `y` is meant to take is lost.
  assign y = a + b;
  assign y = s ? a : b;
  assign y = (a + b) & w;
  // An operand too long to quote is named by where it stands.
  assign y = s ? (a + a) * (a - a) + (a ^ a) + (a | a) + a : b;
endmodule
