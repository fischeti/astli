// A member selected after parentheses, which Synopsys VCS or RTL Architect
// was reported to reject and Verible's parser rejects, whatever the member
// is: a struct's field, an interface's signal, a method. Where the
// parentheses hold a name, a hierarchical or package-scoped one, or a select
// of one, they change nothing and the fix deletes them; around anything
// else, there is no fix.
package p;
  typedef struct packed {
    logic [3:0] f;
    logic [3:0] h;
  } s_t;
  s_t s = '0;
endpackage

interface bus_if;
  logic [3:0] data;
endinterface

module reported (
  input  logic       sel_i,
  input  p::s_t      a_i,
  output logic [3:0] a_o,
  output logic [3:0] b_o,
  output logic [3:0] c_o,
  output logic [3:0] d_o,
  output logic [3:0] e_o,
  output logic [3:0] f_o,
  output logic [3:0] g_o,
  output logic [3:0] h_o,
  output int         n_o
);
  p::s_t s, t;
  p::s_t [1:0] arr;
  bus_if bus ();
  string str;

  assign a_o = (s).f;
  assign b_o = (arr[1]).h;
  assign c_o = ((t)).f;
  assign d_o = ( bus ).data;
  assign e_o = (p::s).h;
  assign f_o = (reported.s).f;
  assign g_o = (p::s_t'(a_i)).f;
  assign h_o = (sel_i ? s : t).h;
  initial n_o = (str).len();
endmodule
