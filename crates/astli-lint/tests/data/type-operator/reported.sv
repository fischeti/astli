// `type(...)` anywhere but as a type parameter's value, which Synopsys VCS
// or RTL Architect was reported to reject: declaring a variable, a typedef,
// a cast, a comparison of types, a system function's argument, and the
// value of a parameter that is not a type parameter.
module reported #(
  parameter int W = 8,
  parameter int B = $bits(type(W))
) (
  input  logic [W-1:0] a_i,
  output logic [W-1:0] b_o,
  output logic         same_o,
  output int           bits_o
);
  typedef type(a_i) word_t;

  var type(a_i) b;
  word_t c;

  assign b = a_i;
  assign c = type(a_i)'(b);
  assign b_o = c;
  assign same_o = type(b) == type(c);
  assign bits_o = $bits(type(b));
endmodule
