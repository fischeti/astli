// What waits for no edge: an assignment where every path writes, a latch for
// the bits some path leaves alone. A branch is a mux for what its arms
// differ in, and a constant condition runs one arm alone. A `case` that
// covers every value needs no `default`; where its enum has no member for a
// value, or `unique` rules it out, what is not written is undefined.
module top #(parameter bit WIDE = 0) (
  input logic a, b, c,
  input logic [1:0] sel,
  input logic [7:0] x, y,
  input logic signed [3:0] s,
  output logic [7:0] partial, nested, defaulted, full, wild, masked, ranged, overlapping,
  output logic [7:0] member, one_of, first, chained, chosen, listed, starred,
  output logic [7:0] latched, half, read_back, missing, sometimes, silent,
  output logic [2:0] sign,
  output logic [7:0] decoded, untouched, alternative, guarded
);
  typedef enum logic [1:0] {Idle, Busy, Done} state_t;
  state_t state;
  assign state = state_t'(sel);

  always_comb begin
    partial = x;
    if (a) partial[3:0] = y[7:4];
  end
  always_comb
    if (a) nested = b ? x : y;
    else if (b) begin
      if (c) nested = '0;
      else nested = x;
    end else nested = y;
  always_comb
    case (sel)
      default: defaulted = '0;
      2'd1, 2'd2: defaulted = x;
      2'd3: defaulted = y;
    endcase
  always_comb
    case (sel)
      2'd0: full = x;
      2'd1: full = y;
      2'd2: full = '1;
      2'd3: full = x + y;
    endcase
  always_comb
    casez (x[3:0])
      4'b1???: wild = 8'd3;
      4'b01??: wild = 8'd2;
      4'b00?1: wild = 8'd1;
      4'b000x: wild = 8'd9;
      default: wild = 8'd0;
    endcase
  always_comb
    casex (x[3:0])
      4'b1xx0: masked = y;
      4'b0z1x: masked = ~y;
      default: masked = x;
    endcase
  always_comb
    case (x) inside
      [8'd3:8'd40]: ranged = y;
      8'b1???_0001, 8'd200: ranged = '1;
      default: ranged = '0;
    endcase
  always_comb
    case (s)
      -4'sd1: sign = 3'd1;
      4'sd7: sign = 3'd2;
      default: sign = 3'd0;
    endcase

  // Two items may match, and each writes bits of its own.
  always_comb begin
    overlapping = y;
    casez (x[3:0])
      4'b1???: overlapping[3:0] = 4'd1;
      4'b?1??: overlapping[5:2] = x[7:4];
      4'b??1?: if (a) overlapping = '0;
      default: overlapping[7] = b;
    endcase
  end

  // The value 3 is no member's.
  always_comb
    case (state)
      Idle: member = x;
      Busy: member = y;
      Done: member = '0;
    endcase
  always_comb
    unique case (x[3:0])
      4'd1: one_of = x;
      4'd2: one_of = y;
    endcase
  always_comb
    priority if (a) first = x;
    else if (b) first = y;
  always_comb begin
    chained = y;
    unique if (sel == 2'd1) chained = x;
    else if (sel[1]) chained[0] = 1'b0;
  end

  // `unique` and `unique0` say that no two items match, whatever they compare,
  // and `priority` does not. Of a single item it says nothing.
  logic [3:0] hot;
  assign hot = 4'd1 << sel;
  always_comb
    unique case (1'b1)
      hot[0], hot[3]: decoded = x;
      hot[1]: decoded = y;
      default: decoded = '0;
    endcase
  always_comb begin
    untouched = '1;
    unique0 case (1'b1)
      hot[0]: untouched = x;
      hot[1]: untouched[3:0] = y[3:0];
    endcase
  end
  always_comb begin
    alternative = y;
    unique0 if (hot[0]) alternative = x;
    else if (hot[1]) alternative = ~x;
    else if (hot[2]) alternative = '0;
  end
  always_comb begin
    guarded = x;
    if (a)
      unique case (1'b1)
        hot[0]: guarded = y;
        hot[1]: guarded = ~y;
        hot[2]: guarded = '0;
        hot[3]: guarded = x + y;
      endcase
  end

  always_comb
    if (WIDE) begin
      for (int i = 0; i < 8; i++) chosen[i] = x[7 - i];
    end else chosen = x;
  always @(x or a) listed = a ? x : 8'h0f;
  always @* begin
    starred <= x;
    if (b) starred <= y;
  end

  // Latches: all of one, half of one whose other half is not, one the
  // process reads itself, and a value no item has.
  always_latch if (a) latched <= x;
  always_comb begin
    half[7:4] = y[3:0];
    if (b) half[3:0] = x[3:0];
  end
  always_comb begin
    if (a) read_back = x;
    sometimes = read_back ^ y;
  end
  always_comb
    case (sel)
      2'd0: missing = x;
      2'd2: missing = y;
    endcase
  always_comb
    case (sel)
      2'd0: if (a) silent = x;
      default: ;
      2'd2: silent = y;
    endcase
endmodule
