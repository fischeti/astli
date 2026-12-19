// An instance has a connection for each port of its definition, in the
// definition's order however they are written: an input's given to the
// port's type, an output's by itself, a `.name`'s and a `.*`'s too, and
// one left out unconnected.
module child #(parameter int W = 4) (
  input logic [W-1:0] a,
  input logic b,
  output logic [W-1:0] y,
  input logic c,
  input logic d
);
  assign y = b ? a : '0;
endmodule

module top;
  logic [1:0] narrow;
  logic [7:0] wide;
  logic b;
  logic c;
  child #(.W(8)) u (.y(wide), .c, .a(narrow), .*);
endmodule
