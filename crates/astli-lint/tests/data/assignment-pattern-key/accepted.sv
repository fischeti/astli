// Keys that are not scoped names or casts: a plain name, a member, a
// literal, an expression, `default`, a type, and what a macro's body or
// its argument writes.
`define KEYED(k) '{k: 1, default: 0}
`define SCOPED '{p::A: 1, int'(1): 2}

package p;
  typedef enum int {
    A = 0,
    B = 1
  } e_t;
endpackage

typedef struct packed {
  logic [7:0] lo;
  logic [3:0] hi;
} s_t;

module accepted
  import p::*;
(
  output int a_o[2],
  output int b_o[2],
  output int c_o[2],
  output s_t s_o,
  output s_t t_o,
  output int d_o[2],
  output int e_o[2]
);
  localparam int N = 1;

  assign a_o = '{A: 1, B: 2};
  assign b_o = '{0: 3, N: 4};
  assign c_o = '{N - 1: 5, default: 6};
  assign s_o = '{lo: '1, hi: '0};
  assign t_o = s_t'{int: '0, logic: '1};
  assign d_o = `KEYED(p::A);
  assign e_o = `SCOPED;
endmodule
