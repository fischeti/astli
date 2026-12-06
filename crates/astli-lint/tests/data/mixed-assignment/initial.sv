// An `initial` block sets a signal up with `=` and drives it with `<=` after
// each edge, a testbench's way; the wait between the two keeps them apart.
module initial_block (
  input logic clk_i
);
  logic valid, ready;

  initial begin
    valid = 1'b0;
    ready = 1'b0;
    forever begin
      @(posedge clk_i);
      valid <= #1 1'b1;
      ready <= #1 1'b1;
    end
  end

  final begin
    valid = 1'b0;
    valid <= 1'b1;
  end
endmodule
