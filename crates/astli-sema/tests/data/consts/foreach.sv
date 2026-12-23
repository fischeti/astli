// A `foreach` in a constant function runs as nested loops, the first
// variable the outermost, each from its dimension's left bound to its
// right, unpacked dimensions before packed ones. Each variable is an `int`.
// A position left empty is not iterated; a dynamic array, a queue and a
// string are walked as far as their value holds, and `break` leaves the
// whole loop.
package p;
  // The indices in the order they are visited, the first variable the most
  // significant digit.
  function automatic int order();
    int a[2][3];
    int seen = 0;
    foreach (a[i, j]) seen = seen * 10 + i * 3 + j;
    return seen;
  endfunction

  // `[3:1]` counts down.
  function automatic int down();
    int a[3:1];
    int seen = 0;
    foreach (a[i]) seen = seen * 10 + i;
    return seen;
  endfunction

  // The packed dimensions after the unpacked one, a position left out.
  function automatic int packed_dims();
    bit [3:0][1:0] b[2];
    int count = 0;
    foreach (b[i, , k]) count += 1 + k;
    return count;
  endfunction

  function automatic int fill(int n);
    int values[4];
    int total = 0;
    foreach (values[i]) values[i] = n * i;
    foreach (values[i]) total += values[i];
    return total;
  endfunction

  function automatic int queue_sum();
    int q[$] = '{5, 6, 7};
    int total = 0;
    foreach (q[i]) total += q[i] * i;
    return total;
  endfunction

  function automatic int dynamic_rows();
    int rows[][] = '{'{1, 2}, '{3}};
    int count = 0;
    foreach (rows[i, j]) count += rows[i][j];
    return count;
  endfunction

  function automatic int length(string text);
    int count = 0;
    foreach (text[i]) count++;
    return count;
  endfunction

  function automatic int first_over(int limit);
    int a[8];
    int found = -1;
    foreach (a[i]) begin
      if (i * i > limit) begin
        found = i;
        break;
      end
    end
    return found;
  endfunction

  // A dynamic dimension inside one left out has no one size.
  function automatic int inner_dynamic();
    int rows[][] = '{'{1, 2}, '{3}};
    int count = 0;
    foreach (rows[, j]) count++;
    return count;
  endfunction

  // What an associative array holds is not evaluated.
  function automatic int keys();
    int by_name[string];
    int count = 0;
    foreach (by_name[key]) count++;
    return count;
  endfunction

  localparam int Order = order();
  localparam int Down = down();
  localparam int PackedDims = packed_dims();
  localparam int Fill = fill(2);
  localparam int QueueSum = queue_sum();
  localparam int DynamicRows = dynamic_rows();
  localparam int Length = length("foreach");
  localparam int FirstOver = first_over(10);
  localparam int InnerDynamic = inner_dynamic();
  localparam int Keys = keys();
endpackage
