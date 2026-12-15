// An include guard is no item: reported at the function inside it.
`ifndef GUARDED_SV
`define GUARDED_SV
function automatic int clog2(int value);
  return $clog2(value);
endfunction
`endif
