// option: conversions true
// With `conversions`, an unsigned value given to a signed target as wide
// as it is reported too, as its top bit becomes the sign: by an
// assignment, an initialiser, a connection either way, an argument and a
// `return`. A wider target extends it with zeros, a number that stays
// positive; a constant sema knows, or a fill, is a pattern of bits its
// author chose.
module sub (input logic signed [7:0] i, output logic [7:0] o);
  assign o = i;
endmodule

module t (
  input logic [7:0] b,
  output logic signed [7:0] y,
  output logic signed [15:0] z
);
  logic signed [7:0] d = b;
  logic signed [7:0] e;
  function automatic logic signed [7:0] f(input logic signed [7:0] x);
    return b;
  endfunction
  assign y = b;
  assign z = b;
  assign y = 8'hff;
  assign y = '1;
  sub u_sub (.i(b), .o(e));
  assign z = f(b);
endmodule
