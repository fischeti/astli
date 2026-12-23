// A `foreach`'s variable stands at the frame the loop stands in, as any
// variable a statement declares, with the type of its array's index: an
// `int`, or an associative array's key.
module top;
  logic [7:0] rows[4];
  logic [7:0] sums[4];
  int by_name[string];
  int grid[string][4];
  always_comb begin
    foreach (rows[i]) sums[i] = rows[i] + i;
  end
  initial begin
    foreach (by_name[key]) by_name[key] = 0;
    foreach (grid[key, column]) grid[key][column] = column;
  end
endmodule
