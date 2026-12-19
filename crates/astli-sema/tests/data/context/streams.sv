// A stream is an unsigned vector as wide as its operands together, each
// taken by itself, four-state if any of them is. Given to a wider target it
// is left-aligned, zeros filling it from the right, not extended. `<<`
// reverses the order of its blocks, of one bit or of a slice's, from the
// right, the last block left as short as it is. An unpacked array streams
// its elements and a struct its members; a queue, whose size only running
// decides, gives a stream no type. `&&&` is `&&` between a condition's
// clauses, and a `matches` clause one bit that is never `x`.
module top (
    input logic clk,
    input logic [7:0] a,
    input logic [7:0] b,
    input logic en,
    output logic [15:0] s,
    output logic [7:0] q
);
  assign s = {>>{a, b}};
  always_ff @(posedge clk) begin
    if (en &&& a[0]) q <= b;
  end
endmodule

module streams;
  typedef struct {
    bit [3:0] hi;
    bit [3:0] lo;
  } pair_t;
  typedef struct packed {
    logic valid;
    logic [6:0] data;
  } flit_t;
  localparam bit [7:0] Bytes[2] = '{8'h12, 8'h34};
  localparam pair_t Pair = '{4'ha, 4'h5};

  localparam bit [15:0] Kept = {>>{8'h12, 8'h34}};
  localparam bit [19:0] Aligned = {>>{8'h12, 8'h34}};
  localparam bit [7:0] Reversed = {<<{8'b0011_0101}};
  localparam bit [15:0] Swapped = {<<8{8'h12, 8'h34}};
  localparam bit [15:0] ByType = {<<byte{16'h1234}};
  localparam bit [5:0] Short = {<<4{6'b11_0101}};
  localparam bit [3:0] Nested = {<<2{{<<{4'b1101}}}};
  localparam bit [11:0] Mixed = {>>{4'ha, 8'hbc}};
  localparam bit [15:0] Unpacked = {>>{Bytes}};
  localparam bit [7:0] Members = {<<4{Pair}};
  localparam bit [15:0] Cast = 16'({<<8{8'h12, 8'h34}});
  localparam flit_t Flit = flit_t'({>>{1'b1, 7'h05}});
  localparam logic Both = 1'b1 &&& 2'd2;

  logic [3:0] n;
  logic [7:0] m;
  byte bq[$];
  logic [31:0] w;
  pair_t p;
  logic [7:0] wide;

  assign w = {>>{n, m}};
  assign w = {>>{bq}};
  assign w = {<<byte{n, m, n}};
  always_comb begin
    if (p matches '{hi: .h, lo: .l} &&& h != l) wide = {<<4{p}};
    if (n == 4'd0 &&& m) wide = '0;
  end
endmodule
