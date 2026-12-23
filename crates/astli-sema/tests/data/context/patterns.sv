// What only the target types: an untyped pattern, by position, by name, by
// type and by default, which fills slots of different types and so stands
// at each; a fill such as `'0`, as wide as what it is given to; a pattern
// chosen between, and a concatenation given to an unpacked array, whose
// parts are its elements. A pattern for an associative array gives an entry
// for each key, and its default is one too.
module top;
  typedef logic [3:0] nibble_t;
  typedef struct packed {
    nibble_t hi;
    logic [7:0] lo;
  } pair_t;
  typedef struct {
    int unsigned width;
    pair_t pair;
  } cfg_t;

  localparam pair_t Default = '{default: '0};
  localparam pair_t Named = '{hi: 4'ha, lo: 8'hbc};
  localparam pair_t Typed = '{nibble_t: 4'h1, default: '1};
  localparam cfg_t Nested = '{width: 8, pair: '{default: 1'b1}};
  localparam cfg_t Spread = '{default: 0};
  localparam logic [7:0] Fill = '1;
  localparam pair_t Cast = pair_t'(12'h5a5);
  localparam logic [7:0] Table [3] = {8'h1, 8'h2, 4'h3};
  localparam pair_t Picked = 1'b0 ? '{default: '0} : '{4'h2, 8'h3};
  localparam logic [15:0] Sum = '{4'h1, 8'h2} + 16'h1;

  pair_t p;
  logic [31:0] q;
  logic [15:0] table_of [string];
  initial table_of = '{"a": 8'h1, "b": q[7:0], default: '1};
  assign p = '{hi: '1, lo: q[7:0]};
  assign q = '0;
endmodule
