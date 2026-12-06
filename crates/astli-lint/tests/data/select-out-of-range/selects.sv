// A constant select outside the range of what it selects from: one past a
// vector's top bit, a part-select reaching past it, a packed and an
// unpacked dimension, an indexed part-select past either end, and a packed
// struct's bits, numbered from 0.
module t #(parameter int W = 8) (input logic [W-1:0] v);
  typedef struct packed {
    logic [3:0] hi;
    logic [3:0] lo;
  } pair_t;
  logic [3:0][7:0] p;
  logic [7:0] u [4];
  pair_t s;
  logic a, c, d, g;
  logic [W-2:0] b;
  logic [1:0] e, f;
  assign a = v[W];
  assign b = v[W:2];
  assign c = p[4][0];
  assign d = u[5][0];
  assign e = v[W -: 2];
  assign f = v[1 -: 3];
  assign g = s[8];
endmodule
