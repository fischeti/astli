// Objects: their variables and methods, what they extend, and handles.
package shapes;
  virtual class shape;
    static int count = 0;
    string name;
    function new(string name = "shape");
      this.name = name;
      count++;
    endfunction
    pure virtual function int area();
    virtual function string text();
      return $sformatf("%s of %0d", name, area());
    endfunction
    static function int made();
      return count;
    endfunction
  endclass

  class square extends shape;
    local int side = 2;
    function new(int side);
      super.new("square");
      this.side = side;
    endfunction
    virtual function int area();
      return side * side;
    endfunction
  endclass

  class cube extends square;
    int height = 10;
    function new(int side);
      super.new(side);
      name = {name, "d"};
    endfunction
    function int area();
      return super.area() * 6;
    endfunction
    virtual function string text();
      return {"a ", super.text()};
    endfunction
  endclass

  class stack #(type T = int, int DEPTH = 2);
    T items [$];
    static int pushed;
    function bit push(T item);
      if (items.size() == DEPTH) return 0;
      items.push_back(item);
      pushed++;
      return 1;
    endfunction
    function T pop();
      return items.pop_back();
    endfunction
    extern function int size();
  endclass

  function int stack::size();
    return items.size();
  endfunction
endpackage

module top;
  import shapes::*;
  logic clk = 0;
  always #5 clk = !clk;

  class node;
    node next;
    int value;
    function new(int value, node next = null);
      this.value = value;
      this.next = next;
    endfunction
    task later(input int cycles, output int sum);
      repeat (cycles) @(posedge clk);
      sum = value + (next == null ? 0 : next.value);
      value++;
    endtask
  endclass

  shape all [3];
  square s;
  cube c, other;
  stack #(logic [7:0], 3) bytes = new;
  stack words = new;
  stack #(shape) held;
  node head;
  int sum, total;

  initial begin
    s = new(3);
    c = new(2);
    all[0] = s;
    all[1] = c;
    foreach (all[i]) if (all[i] != null) $display("%s", all[i].text());
    $display("%0d %0d %0d", shape::made(), shape::count, c.count);
    $display("%0d %0d", $cast(other, all[0]), other == null);
    $display("%0d %0d", $cast(other, all[1]), other == c);
    $display("%0d", other.height);

    for (int i = 0; i < 4; i++) $write("%0d ", bytes.push(8'(300 + i)));
    $display("%0d %h %h", bytes.size(), bytes.pop(), bytes.pop());
    $display("%0d", words.push(300000));
    $display("%0d %0d", stack#(logic [7:0], 3)::pushed, words.pushed);
    held = new;
    void'(held.push(s));
    $display("%s", held.pop().text());

    for (int i = 0; i < 3; i++) head = new(i, head);
    for (node n = head; n != null; n = n.next) total += n.value;
    $display("%0d", total);
    fork
      head.later(2, sum);
      head.next.later(1, total);
    join_any
    $display("%0t %0d %0d", $time, sum, total);
    wait fork;
    $display("%0t %0d %0d %0d", $time, sum, total, head.value);
    for (int i = 0; i < 10000; i++) head = new(i, head.value % 10 == 0 ? null : head);
    $display("%0d %0d", head.value, head.next.next.value);
    $finish;
  end
endmodule
