// A header not found is a region in the scope that includes it, and each
// name it would have declared leads back to it, however it is used.
module m;
  `include "missing.svh"
  localparam int H = FROM_HEADER;
  localparam int W = WIDTH * 2;
  localparam int D = DEPTH + FROM_HEADER;
  typedef header_t [3:0] array_t;
  logic [WIDTH-1:0] bus;
endmodule

// One a file's top level does not follow hides what it would have
// declared from each definition after it, as a package.
`include "missing_pkg.svh"

module n;
  localparam int P = missing_pkg::P;
  import missing_pkg::*;
  localparam int Q = Q_FROM_PACKAGE;
endmodule

// One a class does not follow hides what it would have declared from the
// class and those extending it.
class base;
  `include "missing_members.svh"
endclass

class derived extends base;
endclass

module inherits;
  localparam int P = derived::INHERITED;
endmodule
