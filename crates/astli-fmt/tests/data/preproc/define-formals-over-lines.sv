// A `define whose formals continue on the next line moves with it, and its
// `\`s line up.
module m;
      `define ADD(a,
                  b) ((a) + (b))
    `define CHECK(got,
                  exp = 1) \
  if (got != exp) \
      $error("mismatch");
  int x = `ADD(1, 2);
endmodule
