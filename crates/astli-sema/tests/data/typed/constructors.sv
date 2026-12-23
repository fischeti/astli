// `new[n]` is an array of the type it is given to, and what fills it,
// `new[n](a)`, is given to that type too.
module top;
  int d [];
  int fixed [3];
  initial begin
    d = new [4];
    d = new [4] (fixed);
    d = new [2] ('{1, 2});
  end
endmodule
