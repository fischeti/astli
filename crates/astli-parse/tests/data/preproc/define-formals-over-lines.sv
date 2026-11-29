// Formals may continue on the next line with no `\`: the newline that ends
// a `define is the one after them.
`define ADD(a,
            b) ((a) + (b))
`define CHECK(got,  // what was read
              exp = (1 + 2),
              msg = "mismatch"
             ) \
  if ((got) != (exp)) $error(msg);
`define NO_BODY(a,
                b)
module m;
  int x = `ADD(1, 2);
endmodule
