`timescale 1ns/1ns
// What goes into a task or a function, what comes out, and what stays.
package pkg;
  int calls = 0;
  localparam int Scale = 3;
  function automatic int scaled(int value, int by = Scale);
    calls++;
    return value * by;
  endfunction
endpackage

module top;
  import pkg::*;
  logic clk = 0;
  always #5 clk = ~clk;

  function automatic int unsigned factorial(int unsigned n);
    if (n <= 1) return 1;
    return n * factorial(n - 1);
  endfunction

  function int kept(int by);
    int total;
    total += by;
    kept = total;
  endfunction

  function automatic int fresh(int by);
    int total;
    total += by;
    return total;
  endfunction

  task automatic divide(input int a, b, output int quotient, rest);
    quotient = a / b;
    #2 rest = a % b;
  endtask

  task automatic grow(inout logic [7:0] value, ref int seen);
    value = value + 1;
    seen = seen + int'(value);
    @(posedge clk);
    seen = seen + 1000;
  endtask

  function automatic void swap(ref int a[2]);
    int held = a[0];
    a[0] = a[1];
    a[1] = held;
  endfunction

  int q, r, seen;
  int pair[2] = '{1, 2};
  logic [7:0] byte_ = 8'hff;
  logic [3:0] high, low;

  function automatic logic [7:0] both(logic [3:0] a, logic [3:0] b);
    return {a, b};
  endfunction

  initial begin
    $display("%0d %0d", factorial(5), factorial(12));
    void'(kept(3));
    void'(fresh(3));
    $display("%0d %0d", kept(4), fresh(4));
    divide(17, 5, q, r);
    $display("%0t %0d %0d", $time, q, r);
    fork
      grow(byte_, seen);
      #1 $display("%0t %0d %h", $time, seen, byte_);
    join
    $display("%0t %0d %h", $time, seen, byte_);
    swap(pair);
    $display("%0d %0d", pair[0], pair[1]);
    {high, low} = both(4'ha, 4'h5);
    $display("%h %h", high, low);
    $display("%0d %0d %0d", scaled(4), scaled(4, 5), pkg::calls);
    $finish;
  end
endmodule
