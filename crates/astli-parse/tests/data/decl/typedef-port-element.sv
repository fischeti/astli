// A typedef may name a type through one element of an interface port array.
module a (bus_if bus [2][2]);
  typedef bus[0].id_t t;
  typedef bus[1][0].id_t u;
endmodule
