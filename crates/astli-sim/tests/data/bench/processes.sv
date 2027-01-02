`timescale 1ns/1ps
// What a process waits for, and the loops around it.
module top;
  logic clk = 0;
  logic [3:0] n = 0;
  logic en = 0;
  event go;

  always #5 clk = ~clk;
  always @(posedge clk) if (en) n <= n + 1;

  initial begin : counts
    repeat (2) @(posedge clk);
    $display("%0t two edges", $time);
    en <= 1;
    repeat (3) @(negedge clk);
    $display("%0t n %0d", $time, n);
    wait (n == 6);
    $display("%0t n %0d", $time, n);
    en = 0;
    -> go;
  end

  initial begin : loops
    int i;
    @go;
    $display("%0t go", $time);
    i = 0;
    while (i < 10) begin
      i++;
      if (i == 2) continue;
      if (i == 5) break;
      #1 $display("%0t i %0d", $time, i);
    end
    do i -= 2; while (i > 0);
    $display("i %0d", i);
    for (int a = 0, b = 3; a < b; a++, b--) $display("a %0d b %0d", a, b);
    forever begin
      #1;
      if ($time > 90) break;
    end
    @(posedge clk iff n == 6);
    $display("%0t iff", $time);
    @(clk or en);
    $display("%0t either", $time);
    #0.25 $display("%0t %0.3f", $time, $realtime);
    #3ns;
    $display("%0t", $realtime);
    $finish;
  end

  final $display("the end");
endmodule
