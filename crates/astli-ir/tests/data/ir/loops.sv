// Loops, each unrolled: with a count, over the dimensions of an array, until
// a condition, and left early or for the next turn, where that depends on
// data and where it does not.
module top (
  input logic clk, rst_n, a,
  input logic [7:0] x, y,
  input logic [3:0][7:0] words,
  output logic [7:0] reversed, first, last, odd, summed, skipped, nested,
  output logic [7:0] halved, repeated, done, inner, bounded, held,
  output logic [3:0] count, found, zeros,
  output logic [3:0][7:0] swapped,
  output logic [8:0] below, up_to,
  output logic [3:0] signed_to,
  output logic [7:0] table_o[3]
);
  logic [7:0] grid[3][1:0];
  integer i;

  always_comb for (int i = 0; i < 8; i++) reversed[i] = x[7 - i];
  // The first one from the right, and none is 8.
  always_comb begin
    found = 4'd8;
    for (int i = 0; i < 8; i++)
      if (x[i]) begin
        found = 4'(i);
        break;
      end
  end
  always_comb begin
    first = '0;
    last = '0;
    for (int i = 0; i < 8 && !first[7]; i++) first = {first[6:0], x[i]};
    for (int i = 7; i >= 0; i -= 2) last[i] = y[i] ^ x[i / 2];
  end
  // Statements after a `continue`, and after what may be one.
  always_comb begin
    odd = '0;
    skipped = '1;
    for (int i = 0; i < 8; i++) begin
      if (i % 2 == 0) continue;
      odd[i] = x[i];
      if (y[i]) continue;
      skipped[i] = x[i];
      if (x[i - 1]) break;
      skipped[i - 1] = 1'b0;
    end
  end
  always_comb begin
    count = '0;
    foreach (x[i]) if (x[i]) count++;
    summed = '0;
    foreach (words[i, j]) summed[j] ^= words[i][j];
    foreach (words[i]) swapped[3 - i] = words[i];
  end
  always_comb begin
    foreach (grid[i]) foreach (grid[, j]) grid[i][j] = x + 8'(2 * i + j);
    nested = '0;
    foreach (grid[i, j]) nested = nested ^ (grid[i][j] << i);
  end
  always_comb begin
    automatic int n = 8;
    halved = x;
    while (n > 1) begin
      halved = halved ^ (halved >> n);
      n = n / 2;
    end
    repeated = y;
    repeat (3) repeated = {repeated[6:0], repeated[7] ^ x[0]};
    done = '0;
    do begin
      done[n] = x[n];
      n++;
    end while (n < 4);
    zeros = '0;
    forever begin
      if (zeros == 4'd8 || x[3'(zeros)]) break;
      zeros++;
      if (zeros == 4'd8) break;
    end
  end
  // What leaves the inner loop goes on in the outer one.
  always_comb begin
    inner = '0;
    for (int i = 0; i < 4; i++) begin
      for (int j = 0; j < 4; j++) begin
        if (words[i][j]) break;
        inner = inner + 8'd1;
      end
      if (words[i][7]) break;
      inner[7:4] = inner[7:4] ^ 4'(i);
    end
  end
  // As far as a signal says, which is no further than its bits can.
  always_comb begin
    below = '0;
    up_to = '0;
    signed_to = '0;
    for (int i = 0; i < x[2:0]; i++) below[i] = 1'b1;
    for (int i = 0; i <= y[2:0]; i++) up_to[i] = x[i];
    for (int i = 3; i >= signed'({1'b0, x[1:0]}); i--) signed_to[i] = y[i];
  end
  // Past either end nothing is written.
  always_comb begin
    bounded = '0;
    for (int i = -1; i < 9; i++) bounded[i] = x[i & 7] ^ y[0];
  end
  // A variable of the module that counts, and a path without a write.
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) begin
      for (i = 0; i < 3; i = i + 1) table_o[i] <= 8'(i);
    end else if (a) begin
      for (i = 0; i < 3; i = i + 1)
        if (words[i][0]) table_o[i] <= words[i];
    end
  always_ff @(posedge clk)
    for (int i = 0; i < 8; i++)
      if (x[i] && !y[i]) held[i] <= a;
endmodule
