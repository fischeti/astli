// The processes that stay opaque, each whole: they have no hardware, or none
// that is sure.
module top (
  input logic clk, rst_n, set_n, a, b,
  input logic [7:0] x, y,
  input logic [2:0] n,
  output logic [7:0] endless, recursed, indexed, both_ways, conditional, kept, started, set,
  output logic [7:0] wrong_level, untested, both, gated, waited, forked,
  output logic [7:0] forced, floating, counted, returned, given, partly
);
  function automatic logic [7:0] shift(input logic [7:0] v);
    return v[0] ? v : shift(v >> 1);
  endfunction
  function automatic logic split(input logic [7:0] v, output logic [6:0] rest);
    {split, rest} = v;
  endfunction
  logic [7:0] ports[8], alone[8], beside[8], blocking[8], first[8], second[8];
  logic [7:0] reset_beside, vector;
  event go;
  int file;

  // It ends, but no turn is known to be the last.
  always_comb begin
    endless = '0;
    for (int i = 0; i < x + y; i++) endless ^= y >> i;
  end
  always_comb recursed = shift(x);
  // The bits left alone would each be a latch of its own.
  always_comb indexed[n] = a;
  // Each holds what the other writes, at an edge of its own.
  always @(posedge clk) if (a) ports[n] <= x;
  always @(negedge clk) if (b) ports[x[2:0]] <= y;
  // An `always_ff` shares with none, nor does one that resets registers.
  always_ff @(posedge clk) if (a) alone[n] <= x;
  always @(posedge clk) if (b) alone[x[2:0]] <= y;
  always @(posedge clk) if (a) beside[n] <= x;
  always @(posedge clk or negedge rst_n)
    if (!rst_n) reset_beside <= '0;
    else begin
      reset_beside <= x;
      beside[x[2:0]] <= y;
    end
  // What the other reads after a blocking assignment, the order decides.
  always @(posedge clk) if (a) blocking[n] = x;
  always @(posedge clk) if (b) blocking[x[2:0]] = y;
  // The first two could share a memory, but the second holds another that it
  // cannot, and a process is opaque as a whole.
  always @(posedge clk) if (a) first[n] <= x;
  always @(posedge clk) begin
    if (b) first[x[2:0]] <= y;
    if (a) second[n] <= y;
  end
  always @(negedge clk) if (b) second[y[2:0]] <= x;
  // No memory, but bits of one register.
  always @(posedge clk) if (a) vector[n] <= b;
  always @(posedge clk) if (b) vector[x[2:0]] <= a;
  // What is not picked stays what the blocking assignment leaves.
  always @(posedge clk) begin
    both_ways = x;
    both_ways[n] <= a;
  end
  // It writes its argument on the paths that evaluate it alone.
  always_comb begin
    conditional = '0;
    conditional[7] = a && split(x, conditional[6:0]);
  end
  // What a static variable of a block holds outlives the process.
  always_comb begin
    logic [7:0] t;
    if (a) t = x;
    kept = t;
  end
  always_comb begin
    static logic [7:0] t = 8'd3;
    started = x + t;
    t = x;
  end
  always_ff @(posedge clk or negedge rst_n or negedge set_n)
    if (!rst_n) set <= '0;
    else if (!set_n) set <= '1;
    else set <= x;
  // On the other paths the register would hold, at an edge of its own.
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) begin
      if (a) partly <= '0;
    end else partly <= x;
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
