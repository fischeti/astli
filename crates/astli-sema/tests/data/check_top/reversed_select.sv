// The ends of `[a:b]` are in the order of the range it selects from, packed
// or unpacked, in what the tops build and where it is evaluated: a width of
// 0 turns `[W-1:0]` round, which a design guards, and a definition's
// defaults may leave. `[a:a]` runs neither way, nor does a range of one, and
// a queue's slice of none is empty; `nib_t [0:3]` is a type.
package pkg;
  localparam logic [3:0] K = 4'b1010;
  localparam logic [1:0] Turned = K[0:1];
endpackage

module sub #(parameter int W = 0) (input logic [7:0] x, output logic [7:0] y);
  assign y = x[W-1:0];
endmodule

module unused #(parameter int W = 0) (input logic [7:0] x, output logic [7:0] y);
  assign y = x[W-1:0];
endmodule

module guarded #(parameter int W = 0) (
  input logic [7:0] x, m[0:3], output logic [7:0] a, b, c, d, s[0:1], output logic e, f
);
  function automatic logic [7:0] low(input logic [7:0] v);
    if (W > 0) return v[W-1:0];
    return v;
  endfunction
  assign a = W > 0 ? x[W-1:0] : 0;
  assign b = low(x);
  assign e = W > 0 && x[W-1:0] == 1;
  assign f = W == 0 || x[W-1:0] == 1;
  if (W > 0) assign c = x[W-1:0];
  always_comb begin
    d = x;
    s = m[2:3];
    if (W > 0) begin
      d[W-1:0] = x[7:7];
      s = m[0:W-1];
    end
  end
endmodule

module top (
  input logic [7:0] x, input logic [0:7] up, input logic [0:0] one,
  input logic [3:0][7:0] words, input int i, input logic [7:0] m[0:3],
  output logic [7:0] y[0:15], s[0:1]
);
  typedef logic [3:0] nib_t;
  typedef struct packed {nib_t hi, lo;} pair_t;
  typedef enum logic [1:0] {A, B} state_e;
  localparam type turned_t = nib_t [0:3];
  pair_t pair;
  state_e state;
  logic [7:0] q[$];

  sub #(.W(0)) u_empty (.x, .y(y[0]));
  sub #(.W(2)) u_wide (.x, .y(y[1]));
  guarded u_guarded (.x, .m, .a(), .b(), .c(), .d(), .s(), .e(), .f());

  assign y[2] = x[0:3];
  assign y[3] = up[3:0];
  assign y[4] = up[0:3];
  assign y[5] = words[0:1];
  assign y[6] = words[1][0:3];
  assign y[7] = i[0:3];
  assign y[8] = pair[0:3];
  assign y[9] = state[0:1];
  assign y[10][0:3] = x[3:0];
  assign y[11] = {x[2:2], one[0:0], one[0:1]};
  assign s = m[2:1];
  sub u_connected (.x({x[0:3], x[3:0]}), .y(y[12][0:7]));
  sub u_select (.x(x[0:3]), .y());
  if (pkg::K[0:1] == 1) begin : gen_turned
  end
  always_comb begin
    y[13] = 0;
    case (x[0:1])
      1: y[13][i] = 1;
      default: ;
    endcase
    y[14] = $bits(nib_t [0:3]);
    y[15] = $bits(nib_t [0:3][0:1]);
  end
  initial q = q[1:0];
endmodule
