// A name a package declares stands at the package's body, whose typed body
// is a frame of the packages' own `Built`: a parameter read and a function
// called from a module, and the package's own body with the function, its
// arguments and the default of one, given to its type.
package math_pkg;
  localparam int unsigned Width = 12;
  function automatic int unsigned clog2(
      int unsigned n, logic [3:0] least = 1'b1);
    return n <= least ? 0 : $clog2(n);
  endfunction
endpackage

module top;
  logic [math_pkg::Width-1:0] data;
  logic [7:0] bits;
  assign bits = math_pkg::clog2(math_pkg::Width);
  assign data = math_pkg::Width;
endmodule
