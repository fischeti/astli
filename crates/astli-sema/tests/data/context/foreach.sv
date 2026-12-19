// A `foreach`'s variable is an `int`, the type of a fixed-size array's
// index, packed or not, of a dynamic array's, a queue's and a string's.
// Each variable walks the dimension of its position, unpacked dimensions
// before packed ones, and a position left empty walks none. The array may
// be a select, a member or a name through a block.
module top;
  typedef struct {
    logic [7:0] items[3];
  } holder_t;

  int fixed[4];
  logic [3:0][7:0] rows[2][3];
  bit [7:0] dynamic[];
  shortint queue[$];
  string text;
  holder_t holder;
  logic [15:0] wide;
  int total;

  if (1) begin : g_block
    byte values[2];
  end

  initial begin
    foreach (fixed[i]) fixed[i] = i + 1;
    foreach (rows[i, j, k, l]) rows[i][j][k][l] = i < j;
    foreach (rows[i, , k]) total = k;
    foreach (rows[1][j]) total = j;
    foreach (dynamic[i]) dynamic[i] = i;
    foreach (queue[i]) queue[i] = i;
    foreach (text[i]) total += i;
    foreach (holder.items[i]) holder.items[i] = i;
    foreach (wide[i]) wide[i] = i;
    foreach (g_block.values[i]) total = g_block.values[i] + i;
  end
endmodule
