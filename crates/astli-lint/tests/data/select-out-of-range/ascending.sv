// A range written ascending, `[0:7]`, reaches outside it the same way, and
// the part reached is written in its order.
module t (input logic [0:7] w, input logic [7:0] u [0:3]);
  logic a, c;
  logic [0:7] b;
  logic [0:1] d;
  assign a = w[8];
  assign b = w[2:9];
  assign c = u[4][0];
  assign d = w[7 +: 2];
  // Inside the range.
  assign b = w[0 +: 8];
  assign d = w[6:7];
endmodule
