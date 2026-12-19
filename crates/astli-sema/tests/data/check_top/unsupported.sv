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

module classy (input logic clk);
  counter c = new();
  initial c.bump(clk);
endmodule

module top (input logic clk);
  sub u_sub (.clk);
  counted u_counted ();
  unrolled u_unrolled ();
  classy u_classy (.clk);
endmodule
