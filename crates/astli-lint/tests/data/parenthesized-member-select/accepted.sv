// Not a member selected after parentheses: a select of a name, parentheses
// around a select, a select of an element after parentheses, and what a
// macro's body or its argument writes.
`define FIELD(v, m) (v).m
`define ID(v) v

module accepted (
  output logic [3:0] a_o,
  output logic [3:0] b_o,
  output logic [3:0] c_o,
  output logic       d_o,
  output logic [3:0] e_o,
  output logic [3:0] f_o
);
  typedef struct packed {
    logic [3:0] f;
    logic [3:0] h;
  } s_t;

  s_t s;
  s_t [1:0] arr;

  assign a_o = s.f;
  assign b_o = (arr[1].h);
  assign c_o = (s)[3:0];
  assign d_o = (s.f)[0];
  // A macro's body and its arguments are text the tree does not parse.
  assign e_o = `FIELD(s, f);
  assign f_o = `ID((s).h);
endmodule
