// The processes that stay opaque, each whole: none that is lowered would be
// exact. A loop, a call and a target that an index picks are still to come;
// the others have no hardware, or none that is sure.
module top (
  input logic clk, rst_n, set_n, a, b,
  input logic [7:0] x, y,
  input logic [2:0] n,
  output logic [7:0] looped, called, indexed, kept, started, set, loaded,
  output logic [7:0] wrong_level, untested, both, gated, waited, forked,
  output logic [7:0] forced, floating, counted, returned, given
);
  function automatic logic [7:0] invert(input logic [7:0] v);
    return ~v;
  endfunction
  event go;
  int file;

  always_comb for (int i = 0; i < 8; i++) looped[i] = x[7 - i];
  always_comb called = invert(x);
  always_ff @(posedge clk) indexed[n] <= a;
  // What a static variable of a block holds outlives the process.
  always_comb begin
    logic [7:0] t;
    if (a) t = x;
    kept = t;
  end
  always_comb begin
    static logic [7:0] t = 8'd3;
    started = x + t;
  end
  always_ff @(posedge clk or negedge rst_n or negedge set_n)
    if (!rst_n) set <= '0;
    else if (!set_n) set <= '1;
    else set <= x;
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) loaded <= y;
    else loaded <= x;
  always_ff @(posedge clk or posedge rst_n)
    if (!rst_n) wrong_level <= '0;
    else wrong_level <= x;
  always_ff @(posedge clk or negedge rst_n) untested <= x;
  always_ff @(edge clk) both <= x;
  always_ff @(posedge clk iff a) gated <= x;
  always @(posedge clk) begin
    @(posedge clk);
    waited <= x;
  end
  always @(posedge clk) fork
    forked <= x;
  join
  always @(a) force forced = x;
  always_comb floating = a ? x : 'z;
  always @(posedge clk) begin
    assert (a) else counted = counted + 1;
  end
  always @(posedge clk) begin
    file = $fopen("log");
    returned <= x;
  end
  always @(go) given = x;
endmodule
