// The `end` moves to a line of its own, so the comment before it ends a line:
// it lines up with others, and the statement breaks as if it was not there.
module m;
  always_comb begin
    a = b; // one
    long_name = c; /* two */ end
  always_ff @(posedge clk) begin
    if (en) for (int i = 0; i < 4; i++) if (strobe[i]) memory[row][8*i+:8] <= x ^ {2{4'(i)}}; /* c */ end
  always_comb begin /* empty */ end
endmodule
