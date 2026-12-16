// `type(...)` as a type parameter's value: the default of a type parameter,
// in a parameter port list or in a body, with `parameter`, `localparam` or
// neither, and a `#(...)` override, by name or by position, of an instance
// or of a class. And what a macro's body or its argument writes.
`define TYPE_OF(v) type(v)
`define ID(t) t

class box #(type T = logic);
  typedef T item_t;
endclass

module sub #(
  parameter type T = logic,
  type U = type(T)
) (
  input  T x_i,
  output U y_o
);
  assign y_o = x_i;
endmodule

module accepted #(
  parameter int W = 8,
  parameter type word_t = logic [W-1:0],
  parameter type copy_t = type(word_t)
) (
  input  word_t a_i,
  output copy_t b_o,
  output copy_t c_o,
  output copy_t d_o
);
  parameter type body_t = type(a_i);
  localparam type local_t = type(a_i);

  body_t b;
  local_t c;
  box#(type(a_i))::item_t d;
  box#(.T((type(a_i))))::item_t e;
  word_t f, g;
  localparam int F = $bits(`TYPE_OF(a_i));
  localparam int G = `ID($bits(type(a_i)));

  assign b = a_i;
  assign c = b;
  assign d = c;
  assign e = d;
  assign f = e;
  assign g = f;
  sub #(.T(type(a_i)), .U(type(b_o))) u_named (.x_i(g), .y_o(b_o));
  sub #(type(a_i), type(c_o)) u_positional (.x_i(g), .y_o(c_o));
  assign d_o = g;
endmodule
