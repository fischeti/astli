// A function or task an included file declares is not reported, called or
// not: the header is shared by its includers. One the module declares itself
// is.
module header;
`include "header.svh"
  function automatic int own_spare();
    return 0;
  endfunction
  int v;
  initial v = used_helper(1);
endmodule
