`timescale 1ns/1ns
// What counts as an error, and what is left out.
module top;
  logic clk = 0;
  logic [3:0] n = 0;
  logic [1:0] state = 0;
  initial repeat (8) #5 clk = ~clk;
  always_ff @(posedge clk) n <= n + 1;

  always_comb assert (n < 3) else $error("n is %0d", n);
  a_follows: assert property (@(posedge clk) n == 1 |=> n == 2);

  initial begin
    assert (n == 0) $display("starts at 0");
    assert (n == 1) else $warning("a warning is no error");
    #12 check(n == 1, "one");
    check(n == 2, "two");
    $info("an info neither");
    unique case (state)
      2'd1: $display("no");
      default: $display("default");
    endcase
    #100 $fatal(1, "gave up at %0t", $time);
  end

  task check(logic holds, string what);
    if (!holds) $error("%s does not hold", what);
  endtask
endmodule

// Only looks, by what no simulator has to have.
module looks (input logic clk_i, input logic [3:0] n_i);
  always @(posedge clk_i) assume ($past(n_i) <= n_i);
endmodule
bind top looks i_looks (.clk_i(clk), .n_i(n));
