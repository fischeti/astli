// By default, a type whose name contains `unused` in any case is meant not
// to be used.
module m;
  typedef logic [3:0] unused_t;
  typedef logic [3:0] UNUSED_WORD;
  typedef logic [3:0] spare_t;
endmodule
