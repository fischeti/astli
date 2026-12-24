// What a process drives is what it writes with the design's parameters: each
// bit a loop reaches, and what a function it calls writes, but nothing in a
// branch that a constant rules out.
module top #(parameter bit P = 0) (
  input logic clk, a, b,
  input logic [7:0] d,
  input logic [2:0] n,
  output logic [7:0] y, apart, guarded, called, mem [4], picked,
  output logic flag, seeded, started, plain
);
  always_comb for (int i = 0; i < 4; i++) y[i] = d[i];
  always_comb for (int i = 3; i < 8; i++) y[i] = ~d[i];

  always_comb for (int i = 0; i < 8; i += 2) apart[i] = d[i];
  always_comb for (int i = 1; i < 8; i += 2) apart[i] = d[i];

  always_comb begin
    guarded = d;
    if (P) flag = a;
  end
  assign flag = b;

  function automatic void set(input logic [7:0] to);
    called = to;
  endfunction
  always_comb set(d);
  always_comb if (a) set(~d);

  // Which word an index picks is not known, so this may be another, and so
  // may what each of the two after it writes.
  always_ff @(posedge clk) mem[n[1:0]] <= d;
  assign mem[2] = d;
  always_ff @(posedge clk) if (a) picked[n] <= b;
  always_ff @(posedge clk) if (b) picked[~n] <= a;

  // An `initial` is a process, and an initial value is none.
  initial seeded = 0;
  always_ff @(posedge clk) seeded <= a;
  logic held = 0;
  always_ff @(posedge clk) held <= a;
  assign started = held;

  // An `always` shares what it writes with others like it.
  always @(posedge clk) if (a) plain <= b;
  always @(posedge clk) if (b) plain <= a;

  // So does a loop's counter in them, and not in an `always_comb`.
  integer shared, sole;
  logic [3:0] w, x;
  always @(posedge clk) for (shared = 0; shared < 2; shared++) w[shared] <= a;
  always @(posedge clk) for (shared = 2; shared < 4; shared++) w[shared] <= b;
  always_comb for (sole = 0; sole < 2; sole++) x[sole] = a;
  always_comb for (sole = 2; sole < 4; sole++) x[sole] = b;

  // A write may reach into a generate block.
  if (1) begin : g_named
    logic reached;
    assign reached = a;
  end
  assign g_named.reached = b;
endmodule
