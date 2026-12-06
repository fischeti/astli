// The same operand on both sides: a signal, a member or a select of it by
// the same constants. A constant on both sides is compared so on purpose,
// a call may return another value each time, and other selects differ.
// What a branch a constant condition rules out holds is not compared.
module top #(parameter int W = 4, parameter bit Check = 1'b0) (
  input  logic [3:0] b,
  input  logic [1:0] i,
  output logic [7:0] y
);
  typedef struct packed {
    logic [3:0] x;
    logic [3:0] z;
  } pair_t;
  pair_t p;

  always_comb begin
    y[0] = b == b;
    y[1] = b[1] < b[1];
    y[2] = p.x != p.x;
    y[3] = b[i] == b[i];
    y[4] = b[0] == b[1];
    y[5] = p.x == p.z;
    y[6] = W == W;
    y[7] = $urandom == $urandom;
    if (Check) y = {8{b == b}};
  end
endmodule
