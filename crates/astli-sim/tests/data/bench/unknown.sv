`timescale 1ns/1ns
// What becomes of `x` and `z`, which a process keeps and the hardware does
// not have: there each is a 0.
module register (
  input  logic       clk_i,
  input  logic [3:0] d_i,
  output logic [3:0] q_o
);
  always_ff @(posedge clk_i) q_o <= d_i;
endmodule

module top;
  logic [7:0] a = 8'b1010_xz01, b = 8'h0f;
  logic [3:0] d = 4'b1x1x, q, never;
  logic clk = 0;
  logic flag;
  int i = 'x;

  register i_register (.clk_i(clk), .d_i(d), .q_o(q));

  always @(posedge flag) $display("%0t rises", $time);

  initial begin
    $display("%b %b %b %b", a & b, a | b, a ^ b, ~a);
    $display("%b %b %b", a == b, a === 8'b1010_xz01, a !== b);
    $display("%b %b %b", |a, &a, ^a);
    $display("%b %b", (a[3] ? 4'b1100 : 4'b1010), a + 1);
    $display("%h %d %0d %o", a, a, a, a);
    $display("%b %0d %b", $isunknown(a), i, never);
    casez (a)
      8'b1010_0?01: $display("no");
      8'b1010_??01: $display("casez");
    endcase
    casex (a)
      8'b1010_0001: $display("casex");
      default: $display("no");
    endcase
    if (flag) $display("no");
    else $display("an unknown `if` is not taken");
    #1 flag = 1;
    #1 flag = 1'bx;
    #1 flag = 1;
    #1 clk = 1;
    #1 $display("%b", q);
  end
endmodule
