// A macro the file defines anywhere is its own: an include guard, which
// defines it after testing it, or a switch set at the top.
`ifndef DEFINED_SVH
`define DEFINED_SVH

`define USE_FIFO
`define WIDTH(n) (n)

module defined;
`ifdef USE_FIFO
  logic fifo;
`endif
`ifdef WIDTH
  logic width;
`endif
`ifdef LATER
  logic later;
`endif
endmodule

`define LATER 1

`endif // DEFINED_SVH
