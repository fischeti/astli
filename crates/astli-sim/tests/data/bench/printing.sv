`timescale 1ns/10ps
// What is printed, and when.
module sub #(
  parameter int At = 2
);
  initial #(At) $display("%m");
endmodule

module top;
  logic [11:0] v = 12'h03a;
  logic [7:0] n = 8'd5;
  int i = -42;
  string s;
  logic later = 0;

  sub i_sub ();
  for (genvar g = 0; g < 2; g++) begin : gen_sub
    sub #(.At(g + 3)) i_inner ();
  end

  initial begin : prints
    $display("[%d] [%0d] [%5d] [%-5d]", n, n, n, n);
    $display("[%d] [%0d] [%h] [%0h]", i, i, i, n);
    $display("[%h] [%b] [%o] [%x]", v, v, n, n);
    $display("[%s] [%10s] [%-10s] [%c]", "text", "text", "text", 8'h41);
    $display("[%f] [%0.1f] [%8.2f] [%e]", 1.5, 2.25, 3.14159, 12345.678);
    $display("[%%] [%t] [%0t]", $time, $time);
    $display("no format ", n, " then ", i);
    $display(n,, i);
    $display;
    $write("one ");
    $write("line\n");
    $displayh(n);
    $displayb(4'd9);
    s = $sformatf("%0d-%s", n, "x");
    $display(s);
    $display("%s", s);
    later <= 1;
    $strobe("strobe %b", later);
    $display("display %b", later);
    #1.234;
    $display("%0t %t %0d", $realtime, $realtime, $time);
    $timeformat(-9, 2, " ns", 12);
    $display("%0t|%t", $realtime, $realtime);
    $timeformat(-12, 0, " ps", 0);
    #1 $display("%t", $realtime);
  end
endmodule
