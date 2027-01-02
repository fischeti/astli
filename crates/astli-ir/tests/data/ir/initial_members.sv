// A member of an unpacked struct may be declared with a value. A variable that
// has none of its own starts with it, but not a net, nor a variable that is
// given a value. An unpacked union's value is the bits its members share.
// Verilator 5.032 does not read these, so an output left floating keeps the
// module from being compared.
package pkg;
  parameter int Id = 9;
  typedef struct {
    bit [7:0] a = 8'h5a;
    bit [7:0] c;
  } pair_t;
  typedef struct {logic a = 1'b1, c;} net_t;
  typedef struct {
    logic [3:0] id = Id;
    logic [3:0] free;
    pair_t pairs[2];
    logic [3:0] tag = 4'h6;
  } nested_t;
  function automatic nested_t changed(logic [3:0] free);
    changed.free = free;
    changed.pairs[1].a = 8'h11;
  endfunction
  typedef union {
    logic [3:0] low;
    logic [7:0] all;
  } shared_t;
  function automatic shared_t written(logic [7:0] all);
    written.all = all;
  endfunction
  parameter shared_t Written = written(8'h8c);
endpackage

module top
  import pkg::*;
(
  input logic clk,
  input bit [7:0] d,
  output wire floating,
  output bit [7:0] kept_o,
  output logic [11:0] nested_o, called, block_o,
  output logic [7:0] given_o, registered_o, half_o, shared_o
);
  assign floating = 1'bz;
  pair_t u;
  assign u.c = d;
  assign kept_o = u.a;

  nested_t nested;
  assign nested.free = d[3:0];
  assign nested.pairs[0] = '{a: d, c: d};
  assign nested_o = {nested.id, nested.pairs[1].a} ^ {8'h0, nested.tag};

  nested_t result;
  assign result = changed(d[3:0]);
  assign called = {result.id, result.pairs[0].a ^ result.pairs[1].a};
  shared_t whole;
  assign whole = Written;
  wire [3:0] low = Written.low;
  always_comb begin
    automatic nested_t first;
    if (d[0]) first.id = d[7:4];
    block_o = {first.id, first.pairs[1].a};
  end

  wire net_t ignored;
  assign ignored.c = d[0];
  // Its own value counts, not the type's.
  pair_t given = '{a: 8'h1, c: 8'h2};
  assign given_o = given.a ^ given.c;
  // A register that is written holds what it is given.
  pair_t registered;
  always_ff @(posedge clk) registered.a <= d;
  assign registered_o = registered.a;
  // Nor does it keep two processes from sharing the rest of a memory.
  pair_t memory[2];
  always @(posedge clk) memory[0].c <= d;
  always @(posedge clk) if (d[0]) memory[0].c <= ~d;
  assign shared_o = memory[0].a ^ memory[0].c;
  pair_t half;
  halved u_halved (.d, .half);
  assign half_o = half.a ^ half.c;
endmodule

module halved (
  input bit [7:0] d,
  output pkg::pair_t half
);
  assign half.c = d;
endmodule
