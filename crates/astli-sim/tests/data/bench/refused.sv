// What a testbench can't be run with.
module top;
  logic clk, data;
  logic [3:0] low = 3, high = 4;
  let max(a, b) = (a > b) ? a : b;
  clocking cb @(posedge clk);
    input data;
  endclocking
  initial @(cb) $display("%b", cb.data);
  initial $display("%0d", max(low, high));
  initial force data = 1;
  always $display("for ever");
  event one, two;
  initial one = two;
  union {int whole; real number;} either;
  initial either.whole = 1;
endmodule
