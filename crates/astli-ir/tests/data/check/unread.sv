// What sema does not read, it reports itself, and the module is no less
// opaque for it.
module top (input logic clk, a, output logic [1:0] q);
  always_ff @(posedge clk)
    randsequence (main)
      main : { q <= a; };
    endsequence
  always_ff @(posedge clk) randcase
    1 : q <= a;
  endcase
endmodule
