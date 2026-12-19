// A header not found is a region not lowered, in the scope that includes
// it: here the file's top level and the module.
`include "missing_top.svh"
module m;
  `include "missing_body.svh"
  logic a;
endmodule
