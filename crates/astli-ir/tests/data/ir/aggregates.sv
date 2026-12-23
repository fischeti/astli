// Values made of parts: structs, arrays, patterns, streams and casts. An
// unpacked array is as wide as its elements together, its first in the
// lowest bits; a stream has the first in the highest.
package pkg;
  typedef struct packed {
    logic valid;
    logic [2:0] kind;
    union packed {
      logic [3:0] raw;
      struct packed {logic [1:0] high, low;} halves;
    } u;
  } word_t;
  typedef struct packed {
    logic [2:0] kind;
    logic [1:0][1:0] pairs;
    struct packed {logic a, b;} flags;
  } nested_t;
  localparam logic [2:0][3:0] Table = {4'd9, 4'd5, 4'd1};
endpackage

module top import pkg::*; (
  input word_t w,
  input logic [7:0] a,
  input logic [3:0] b[2],
  input logic [1:0] n,
  input logic c,
  output logic [8:0] members,
  output word_t by_name, by_order,
  output nested_t by_default,
  output logic [3:0] by_index[3],
  output logic [3:0] by_place[2],
  output logic [3:0] looked_up,
  output logic [7:0] forward, reversed, nibbles, from_array,
  output logic [3:0] to_first, to_second,
  output logic [3:0] copied[2], chosen[2],
  output logic [15:0] repeated,
  output logic [7:0] cast
);
  assign members = {w.valid, w.kind, w.u.halves.low, w.u.raw[2], w.u.halves.high[n[0]], w.kind[n[0]]};
  assign by_name = '{u: a[3:0], valid: c, kind: a[6:4]};
  assign by_order = '{c, 3'd5, a[7:4]};
  assign by_default = '{kind: a[2:0], default: '1};
  assign by_index = '{1: a[3:0], default: 4'd7};
  assign by_place = '{a[7:4], a[3:0]};
  assign looked_up = Table[n];
  assign forward = {>>{a[3:0], a[7:4]}};
  assign reversed = {<<{a}};
  assign nibbles = {<<4{a}};
  assign from_array = {>>{b}};
  assign {>>{to_first, to_second}} = {a, a};
  assign copied = b, chosen = c ? b : '{default: '1};
  assign repeated = {2{a[1:0], {3{c}}, 3'b101}};
  assign cast = 8'(signed'(a[3:0])) + byte'(w.kind);
endmodule
