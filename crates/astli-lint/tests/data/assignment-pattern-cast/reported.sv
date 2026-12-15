// A cast to a type of an untyped assignment pattern, which Verilator 5.054
// rejects, whatever names the type: a typedef, a package's type, a
// parameterised class's type, through any number of parentheses.
package p;
  typedef struct packed {
    logic [3:0] f;
    logic [3:0] h;
  } s_t;
endpackage

class c #(parameter int W = 4);
  typedef logic [W-1:0] w_t;
endclass

module reported (
  output p::s_t a_o,
  output p::s_t b_o
);
  typedef struct packed {
    logic [3:0] f;
    logic [3:0] h;
  } s_t;

  s_t s, t;
  c#(.W(2))::w_t w;

  assign s = s_t'('{f: 4'h1, h: 4'h2});
  assign t = s_t'(('{default: '0}));
  assign a_o = p::s_t'('{4'h1, 4'h2});
  assign b_o = p::s_t'( '{f: s.f, h: t.h} );
  assign w = c#(.W(2))::w_t'('{1'b1, 1'b0});
endmodule
