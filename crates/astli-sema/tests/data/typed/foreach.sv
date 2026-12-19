// A `foreach`'s variable stands at the frame the loop stands in, as any
// variable a statement declares, with the type of its array's index: an
// `int`, or unknown for the array's reason where its type is.
module top;
  logic [7:0] rows[4];
  logic [7:0] sums[4];
  int by_name[string];
  always_comb begin
    foreach (rows[i]) sums[i] = rows[i] + i;
  end
  initial begin
    foreach (by_name[key]) by_name[key] = 0;
  end
endmodule
