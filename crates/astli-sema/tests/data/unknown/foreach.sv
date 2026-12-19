// A `foreach`'s variable has the type of its array's index, so it is
// unknown only where the array's type is, and for the same reason: the
// array is the root, not the loop. One over an array sema knows leaves
// nothing unknown.
interface bus_if;
  logic [7:0] data[4];
endinterface

module loops (bus_if bus);
  int fixed[4];
  logic [3:0][7:0] packed_rows[2];
  int queue[$];
  string text;
  int by_name[string];
  nettype logic [3:0] wide_t;
  wide_t wide[2];
  initial begin
    foreach (fixed[i]) fixed[i] = i;
    foreach (packed_rows[i, j, k]) packed_rows[i][j][k] = 1'b0;
    foreach (queue[i]) queue[i] = i;
    foreach (text[i]) text[i] = "a";
    // Not modelled: an associative array has no type, so neither has the
    // variable that walks its keys.
    foreach (by_name[key]) by_name[key] = 0;
    // What is read through an interface is found in the instance it is
    // connected to.
    foreach (bus.data[i]) bus.data[i] = '0;
    // An array of a type left opaque leads to the region.
    foreach (wide[i, j]) $display(wide[i][j]);
  end
endmodule
