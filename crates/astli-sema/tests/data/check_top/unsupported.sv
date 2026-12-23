// What astli does not support, from a top: an error where the top builds
// it, a warning where it may, nothing where it never does, and a warning
// in a definition no top reaches.
module sub #(parameter bit On = 0) (input logic clk);
  logic q;
  always_ff @(posedge clk) begin
    randsequence (main) main : { q <= 1'b1; }; endsequence
  end
  if (On) begin : g_on
    always_ff @(posedge clk) begin
      randsequence (main) main : { q <= 1'b0; }; endsequence
    end
  end
endmodule

module unreached (input logic clk);
  logic q;
  always_ff @(posedge clk) begin
    randsequence (main) main : { q <= 1'b1; }; endsequence
  end
endmodule

// A width a system function astli does not evaluate decides is one cause,
// told where the call stands, however many declarations and checks it
// leaves unknown.
module counted #(parameter int W = $countbits(4'b0110, 1'b1)) (output logic [W-1:0] y);
  localparam int V = W * 2;
  logic [V-1:0] z;
  assign y = z;
  assign z = '0;
  // So is what decides a generate construct.
  if (V > 2) begin : g_wide
  end
endmodule

// A loop past the blocks astli unrolls is told at its condition.
module unrolled;
  for (genvar i = 0; i < 100000; i++) begin : g_each
  end
endmodule

// A class's contents are warnings whatever the tops: sema builds no class
// for a top, but reads each at its defaults.
class counter;
  int unsigned seen [string];
  task automatic bump(input logic clk);
    randsequence (main) main : { seen["a"] = 1; }; endsequence
  endtask
endclass

// An associative array has a type, so one a package declares and a top
// reads is no cause; what a constant one holds is not evaluated, nor is a
// function that declares one, each a cause where a width needs it.
package tables;
  int seeds [string];
  localparam int Widths [string] = '{"a": 4, default: 8};

  function automatic int distinct(int n);
    int seen [int];
    for (int i = 0; i < n; i++) seen[i % 3] = 1;
    return seen.num();
  endfunction
endpackage

module keyed (output int y);
  localparam int Distinct = tables::distinct(8);
  localparam int Sizes [2] = '{4, 8};
  // An array's method but `size` is a cause, called without parentheses
  // too.
  logic [Sizes.sum-1:0] total;
  logic [tables::Widths["a"]-1:0] row;
  logic [Distinct-1:0] column;
  initial begin
    tables::seeds["a"] = 1;
    y = tables::seeds["a"] + tables::seeds.num();
    row = '0;
    column = '0;
    total = '0;
  end
endmodule

module classy (input logic clk);
  counter c = new();
  initial c.bump(clk);
endmodule

module top (input logic clk);
  sub u_sub (.clk);
  counted u_counted ();
  unrolled u_unrolled ();
  classy u_classy (.clk);
  keyed u_keyed (.y());
  smallest u_smallest ();
endmodule

// A constant function that sorts a queue, which astli does not, is told
// where it is called, once a width needs it.
module smallest;
  function automatic int least();
    int q [$] = {3, 1, 2};
    q.sort();
    return q[0];
  endfunction
  localparam int Least = least();
  logic [Least-1:0] row;
  assign row = '0;
endmodule
