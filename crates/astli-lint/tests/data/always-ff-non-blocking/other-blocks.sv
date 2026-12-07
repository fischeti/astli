// Only `always_ff` and an `always` waiting for edges are sequential:
// blocking assignments in `always_comb`, a level-sensitive `always` and
// `initial` are another rule's business.
module other_blocks (
  input  logic a_i,
  output logic b_o
);
  logic c;
  always_comb b_o = a_i;
  always @(a_i) c = a_i;
  always @* c = a_i;
  always #5 c = ~c;
  initial c = 1'b0;
endmodule
