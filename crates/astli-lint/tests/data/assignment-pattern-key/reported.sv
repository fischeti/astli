// A key scoped by a package, `$unit` or a class, or a cast, which Synopsys
// VCS or RTL Architect was reported to reject: in array and struct
// patterns, typed and untyped, nested, and in a testbench's process.
package p;
  typedef enum int {
    A = 0,
    B = 1
  } e_t;
  typedef logic [7:0] byte_t;
endpackage

class c #(int W = 8);
  localparam int C = 0;
  typedef logic [W-1:0] word_t;
endclass

localparam int U = 1;

typedef int arr_t[2];
typedef struct packed {
  p::byte_t lo;
  logic [3:0] hi;
} s_t;

module reported (
  output int   a_o[2],
  output int   b_o[2],
  output int   c_o[2],
  output s_t   s_o,
  output s_t   t_o,
  output int   n_o[2][2]
);
  localparam int T[2] = '{p::A: 1, p::B: 2};
  localparam arr_t V = arr_t'{c#(8)::C: 3, $unit::U: 4};
  localparam int W[2] = '{int'(0): 5, 32'(1): 6};
  localparam arr_t X = arr_t'{signed'(0): 7, p::e_t'(1): 8};

  assign a_o = T;
  assign b_o = V;
  assign c_o = W;
  assign s_o = '{p::byte_t: '1, default: '0};
  assign t_o = s_t'{c#(4)::word_t: '0, default: '1};
  assign n_o = '{p::A: '{p::B: 1, default: 0}, default: '{int'(0): 2, default: 3}};

  initial begin
    int r[2];
    r = '{p::A: 0, p::B: X[0]};
    assert (r == '{c#(8)::C: 0, int'(1): X[1]});
  end
endmodule
