// A stream is as wide as its operands together, and one given to a wider
// target is padded with zeros on its right; a value narrower than a stream
// it is unpacked into is an error. One as wide is quiet.
module top (
  input logic [7:0] a_i,
  input logic [3:0] b_i,
  output logic [11:0] s_o,
  output logic [15:0] w_o,
  output logic [7:0] x_o,
  output logic [7:0] y_o
);
  assign s_o = {>>{a_i, b_i}};
  assign w_o = {<<4{a_i, b_i}};
  assign {>>{x_o, y_o}} = a_i;
endmodule
