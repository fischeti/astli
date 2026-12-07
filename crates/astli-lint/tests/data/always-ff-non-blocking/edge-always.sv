// An `always` waiting for edges alone, which `always-ff` would have written
// `always_ff`, is sequential logic the same: a blocking assignment to a
// variable it does not declare races with its readers. A block that waits
// again inside, as a testbench's does, is not, nor is one with a level in its
// list.
module edge_always (
  input  logic       clk_i,
  input  logic       rst_ni,
  input  logic       en_i,
  input  logic [7:0] d_i,
  output logic [7:0] q_o,
  output logic [7:0] r_o
);
  logic [7:0] count_q, tmp_q;

  always @(posedge clk_i) q_o = d_i;

  always @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) begin
      count_q = '0;
      r_o <= '0;
    end else begin
      count_q += 1;
      count_q++;
      r_o <= count_q;
    end
  end

  always @(posedge clk_i, negedge rst_ni) tmp_q = d_i;
  always @(edge clk_i iff en_i) tmp_q = d_i;

  // A variable declared in the block is the block's own.
  always @(posedge clk_i) begin
    automatic logic [7:0] next;
    next = d_i;
    q_o <= next;
  end

  // Not edges alone, or the block waits again.
  always @(posedge clk_i or d_i) q_o = d_i;
  always @(posedge clk_i) begin
    #1 q_o = d_i;
  end
  always @(posedge clk_i) begin
    @(negedge clk_i);
    q_o = d_i;
  end

  // A delayed non-blocking assignment is still non-blocking.
  always @(posedge clk_i) q_o <= #1 d_i;
endmodule
