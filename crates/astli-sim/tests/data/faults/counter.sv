// A counter that is tested well, but for its `clear`, in two widths.
`define MAX(a, b) ((a) > (b) ? (a) : (b))

module top;
  logic clk = 0, rst_n = 0, up = 0, clear = 0;
  logic [3:0] narrow;
  logic [7:0] wide;
  logic [7:0] most;
  logic odd;

  counter #(4) i_narrow (.count(narrow), .*);
  counter #(8) i_wide (.count(wide), .*);
  larger i_larger (.a(wide), .b({4'd0, narrow}), .most, .odd);

  always #1 clk = !clk;

  initial begin
    @(negedge clk) rst_n = 1;
    up = 1;
    repeat (20) @(negedge clk);
    up = 0;
    @(negedge clk);
    if (wide != 20) $error("wide is %0d", wide);
    if (narrow != 4) $error("narrow is %0d", narrow);
    if (most != 20) $error("most is %0d", most);
    $finish;
  end
endmodule

module counter #(parameter int Width = 1) (
  input logic clk, rst_n, up, clear,
  output logic [Width-1:0] count
);
  logic [Width-1:0] next;
  always_comb begin
    next = count;
    if (up && !clear) next += 1;
    if (clear) next = '0;
  end
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) count <= '0;
    else count <= next;
endmodule

// Its `odd` is never looked at, and one bit of `a - b` is that of `a + b`.
module larger (
  input logic [7:0] a, b,
  output logic [7:0] most,
  output logic odd
);
  assign most = `MAX(a, b);
  logic sum;
  assign sum = a + b;
  assign odd = sum ^ a[1];
endmodule
