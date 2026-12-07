// Formals with no `)` take the rest of the file, and are reported.
`define ONE 1
module m;
  int x = `ONE;
endmodule
`define BROKEN(a,
               b
module n;
  int y = `ONE;
endmodule
