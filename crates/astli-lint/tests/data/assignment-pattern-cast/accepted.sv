// Not a cast of an untyped pattern to a type: a typed pattern, a size or
// signing cast, a cast of anything else, a cast of a pattern already typed,
// and a cast whose parentheses hold more than the pattern.
`define CAST(t, v) t'(v)

module accepted (
  input  logic [7:0] x_i,
  output logic [7:0] a_o,
  output logic [7:0] b_o,
  output logic [7:0] c_o,
  output logic [7:0] d_o,
  output logic [7:0] e_o
);
  typedef struct packed {
    logic [3:0] f;
    logic [3:0] h;
  } s_t;

  s_t s, t, u;

  assign s = s_t'{f: 4'h1, h: 4'h2};
  assign a_o = 8'(x_i);
  assign b_o = signed'(x_i);
  assign t = s_t'(x_i);
  assign u = s_t'(s_t'{default: '0});
  assign c_o = s;
  assign d_o = t ^ u;
  // A macro's body and its arguments are text the tree does not parse.
  assign e_o = `CAST(s_t, '{default: '1});
endmodule
