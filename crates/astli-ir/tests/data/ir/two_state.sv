// A two-state variable never holds an `x`: one it is given is 0, and so is
// what is read past its end. Arithmetic on an `x` is still any value.
// Verilator, which has no `x`, gives any value for these too, so an output
// left floating keeps the module from being compared.
module top (
  input logic clk, a,
  input logic [2:0] at,
  input logic signed [2:0] s,
  input logic [7:0] x,
  input logic [2:0][3:0] cells,
  output wire floating,
  output bit given, chosen, from_logic,
  output bit [3:0] joined, from_rows,
  output bit [1:0] stored,
  output logic past, bit_o,
  output logic [1:0] up, down,
  output logic [3:0] exact,
  output logic [7:0] row, signed_row,
  output int extended, divided,
  output bit [7:0] picked, member, sliced, constant_row
);
  assign floating = 1'bz;
  bit [7:0] rows[5];
  bit [5:1] vector;
  bit [7:0][3:0] full;
  always_comb begin
    foreach (rows[i]) rows[i] = x + 8'(i);
    vector = x[4:0];
    full = {4{x}};
  end
  assign given = 1'bx;
  assign joined = {a, 1'bx, x[0], 1'b1};
  assign chosen = a ? x[0] : 'x;
  assign extended = {1'bx, x};
  assign divided = x / 8'd0;
  always_ff @(posedge clk) stored <= a ? x[1:0] : 2'b1x;

  assign past = vector[9];
  assign bit_o = vector[at];
  assign up = vector[at+:2];
  assign down = vector[at-:2];
  assign row = rows[at];
  assign signed_row = rows[s];
  // Of four-state bits, but given to a two-state variable.
  assign from_logic = x[4'(at) + 4'd3];
  assign from_rows = cells[at[1:0]];
  // Past the end, a member that is declared with a value is that.
  typedef struct {bit [7:0] a = 8'h5a, b;} pair_t;
  pair_t pairs[3], two[2];
  assign pairs[0] = '{x, ~x};
  assign pairs[1] = '{~x, x};
  assign pairs[2] = '{x, x};
  assign picked = pairs[at].a;
  assign member = pairs[at].b;
  assign two = pairs[s+:2];
  assign sliced = two[0].a ^ two[1].b;
  assign constant_row = pairs[3].a;
  // Every index is within.
  assign exact = full[at];
endmodule
