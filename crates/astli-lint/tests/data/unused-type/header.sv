// A type an included file declares is not reported, used or not: the header
// is shared by its includers. One the module declares itself is.
module header;
`include "header.svh"
  typedef logic [1:0] own_t;
  used_word_t w;
endmodule
