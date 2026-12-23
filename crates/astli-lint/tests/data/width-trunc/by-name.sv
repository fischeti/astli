// A constant connected by `.name` needs only the bits of its value, as one
// connected by expression does, and a variable all of its own.
module sub (input logic [7:0] depth_i, input logic [7:0] count_i);
endmodule

module top (input logic [15:0] count_i);
  localparam int depth_i = 5;
  sub u_sub (.depth_i, .count_i);
endmodule
