// A constant is folded at the type it stands at, and keeps the
// expression it is folded from; a name of a variable is no constant.
package pkg;
  localparam int unsigned Depth = 16;
endpackage

module top;
  localparam int W = $clog2(pkg::Depth) + 1;
  logic [W-1:0] count;
  logic [7:0] wide;
  function automatic int twice(int x);
    return x * 2;
  endfunction
  assign wide = W + 3'd7;
  assign wide = twice(W);
  assign count = count + 1'b1;
  always_ff @(posedge count[0]) wide <= #1 count;
endmodule
