(* astli_test *)
module tb_counter;
  (* astli_sweep = "4, 8, 16" *) parameter int Width = 8;

  logic             clk, rst_n, en;
  logic [Width-1:0] count;

  counter #(
    .Width(Width)
  ) i_dut (
    .clk_i   (clk),
    .rst_ni  (rst_n),
    .enable_i(en),
    .count_o (count)
  );

  initial clk = 1'b0;
  always #5 clk = ~clk;

  initial begin
    {rst_n, en} = '0;
    @(negedge clk) {rst_n, en} = '1;
    repeat (3) @(negedge clk);
    if (count != 3) $fatal(1, "count is %0d, expected 3", count);
    $finish;
  end
endmodule
