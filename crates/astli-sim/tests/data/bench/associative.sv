// Arrays by key, and what finds its way through them.
module top;
  typedef enum logic [1:0] { Red, Green, Blue } color_e;
  typedef struct { int count; string names [$]; } entry_t;
  int by_number [int];
  int ages [string];
  logic [7:0] memory [logic [31:0]];
  int colors [color_e];
  int any [*];
  int waiting [int][$];
  int nested [int][string];
  int copy [int];
  int key, at;
  string name;
  color_e color;

  function automatic int total(int of [string]);
    int sum = 0;
    foreach (of[i]) sum += of[i];
    return sum;
  endfunction

  initial begin
    $display("%0d %0d %0d", by_number.num(), by_number[3], by_number.exists(3));
    by_number[10] = 1;
    by_number[5] = 2;
    by_number[3]++;
    by_number[3] += 5;
    $display("%0d %0d %0d", by_number.size(), by_number[3], by_number[5]);
    foreach (by_number[i]) $write("%0d:%0d ", i, by_number[i]);
    $display("");
    if (by_number.first(key)) do $write("%0d ", key); while (by_number.next(key));
    $display("%0d", key);
    if (by_number.last(key)) do $write("%0d ", key); while (by_number.prev(key));
    $display("%0d", key);
    copy = by_number;
    by_number.delete(3);
    $display("%0d %0d", by_number.exists(3), copy.exists(3));
    by_number.delete();
    $display("%0d %0d", by_number.num(), copy.num());

    ages["eve"] = 30;
    ages["adam"] = 31;
    foreach (ages[who]) $write("%s %0d ", who, ages[who]);
    void'(ages.first(name));
    $display("%s %0d", name, total(ages));

    memory[32'h8000_0000] = 8'h12;
    memory[32'h10] = 8'hff;
    memory[32'h10][3:0] = 4'h0;
    $display("%h %h %h", memory[32'h10], memory[32'h8000_0000], memory.exists(32'h11));

    colors[Blue] = 4;
    colors[Red] = 1;
    color = Red;
    at = colors.next(color);
    $display("%0d %s", at, color.name());

    any[8'd200] = 1;
    any[32'd200]++;
    $display("%0d %0d", any.num(), any[200]);

    waiting[4].push_back(1);
    waiting[4].push_back(2);
    waiting[1].push_back(3);
    at = waiting[4].pop_front();
    $display("%0d %0d %0d %0d", at, waiting[4].size(), waiting[1][0], waiting.num());
    nested[1]["a"] = 5;
    nested[1]["b"] = 6;
    $display("%0d %0d %0d", nested[1]["b"], nested[1].num(), nested.exists(2));
    $finish;
  end
endmodule
