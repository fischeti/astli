// Each iteration of a generate loop builds a block of its own, and its
// genvar and what the block declares are places of that block's frame, a
// net `seen` declares by its use among them.
module top;
  logic [3:0] q;
  for (genvar i = 0; i < 2; i++) begin : g
    logic d;
    assign d = q[i];
    assign q[i + 2] = d;
    assign seen = d;
  end
endmodule
