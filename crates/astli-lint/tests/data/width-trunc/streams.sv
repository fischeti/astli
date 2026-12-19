// A stream is as wide as its operands together: one given to a narrower
// target loses bits, and one unpacking a wider value leaves its right
// bits unread.
module top (
  input logic [7:0] a_i,
  input logic [23:0] w_i,
  output logic [7:0] n_o,
  output logic [7:0] x_o,
  output logic [7:0] y_o
);
  assign n_o = {>>{a_i, a_i}};
  assign {>>{x_o, y_o}} = w_i;
endmodule
