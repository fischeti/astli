// Arrays of every kind, structs, strings and enums.
module top;
  typedef enum int {Red = 1, Green = 4, Blue} color_e;
  typedef struct {
    int id;
    string name;
    logic [3:0] bits[2];
  } item_t;

  int fixed[4] = '{3, 1, 4, 1};
  logic [7:0] grid[2][3];
  int queue[$], found[$];
  int dynamic[];
  item_t item, other;
  string text = "hello";
  color_e color = Green;
  union {
    logic [3:0] low;
    struct packed {logic [3:0] high, low;} halves;
    logic signed [11:0] all;
  } shared;

  initial begin
    queue.push_back(10);
    queue.push_back(20);
    queue.push_front(5);
    queue.insert(1, 7);
    $display("%0d %0d %0d", queue.size(), queue[0], queue[$]);
    foreach (queue[i]) $display("%0d: %0d", i, queue[i]);
    queue.delete(1);
    fixed[0] = queue.pop_front();
    fixed[1] = queue.pop_back();
    $display("%0d %0d", fixed[0], fixed[1]);
    $display("%0d %0d", queue.size(), queue[0]);
    queue = {queue, 1, 2, 3};
    queue[queue.size()] = 4;
    found = queue[1:2];
    $display("%0d %0d %0d", queue.size(), found.size(), found[1]);
    queue.delete();
    $display("%0d", queue.size());

    dynamic = new[3];
    foreach (dynamic[i]) dynamic[i] = i * i;
    dynamic = new[5](dynamic);
    $display("%0d %0d %0d", dynamic.size(), dynamic[2], dynamic[4]);

    foreach (grid[i, j]) grid[i][j] = i * 16 + j;
    $display("%h %h %h", grid[0][2], grid[1][0], grid[1][2]);
    $display("%0d", fixed.sum());
    fixed[2] = 40;
    $display("%0d %0d", fixed[2], fixed.sum());

    item = '{id: 7, name: "seven", bits: '{1, 2}};
    other = item;
    other.name = {other.name, "-", "up"};
    other.bits[1] = 4'hf;
    $display("%0d %s %h", item.id, item.name, item.bits[1]);
    $display("%0d %s %h %0d", other.id, other.name, other.bits[1], other.name.len());

    $display("%s %s %s", text.toupper(), text.substr(1, 3), text == "hello" ? "same" : "not");
    text = {text, " there"};
    $display("%0d %c", text.len(), text[6]);

    $display("%s %0d", color.name(), color);
    color = color.next();
    $display("%s %0d %s", color.name(), color, color.next().name());

    shared.all = -12'sd3;
    shared.halves = 8'h5d;
    $display("%h %h %h %0d", shared.low, shared.halves, shared.all, shared.all);
  end
endmodule
