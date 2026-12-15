// A macro an included header defines is still reported: the rule reads one
// file, and the header may change under it.
`include "header.svh"
module header;
`ifdef FROM_HEADER
  logic a;
`endif
endmodule
