// A stream given to a target is left-aligned, zeros filling a wider one
// from the right, and a narrower one, which is an error, takes its leftmost
// bits; a value unpacked into a stream gives it its leftmost bits. Neither
// is the extension on the left an operand or an assignment makes. `&&&` is
// `&&` between a condition's clauses.
module top (
    input logic clk,
    input logic en,
    input logic [7:0] a,
    input logic [7:0] b,
    input logic [23:0] wide
);
  logic [15:0] equal;
  logic [19:0] wider;
  logic [11:0] narrower;
  logic [7:0] hi;
  logic [7:0] lo;
  logic [7:0] q;
  assign equal = {>>{a, b}};
  assign wider = {>>{a, b}};
  assign narrower = {<<8{a, b}};
  assign {>>{hi, lo}} = wide;
  always_ff @(posedge clk) begin
    if (en &&& a[0]) q <= b;
  end
endmodule
