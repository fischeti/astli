// option: kind all-async
// Each register that does not reset asynchronously is reported, whether it
// resets at its clock's edge, by a signal known as a reset or not, or not at
// all, and once for a process. A latch is no register, and a memory has no
// reset to take.
module resets (
  input  logic       clk_i,
  input  logic       rst_ni,
  input  logic       clear_i,
  input  logic       en_i,
  input  logic       d_i,
  output logic [6:0] q_o
);
  logic mem[4];
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) q_o[0] <= 1'b0;
    else q_o[0] <= d_i;
  end

  always_ff @(posedge clk_i) begin
    if (!rst_ni) q_o[1] <= 1'b0;
    else q_o[1] <= d_i;
  end
  always_ff @(posedge clk_i) begin
    if (clear_i) q_o[2] <= 1'b0;
    else q_o[2] <= d_i;
  end
  always_ff @(posedge clk_i) begin
    q_o[3] <= d_i;
    if (en_i) q_o[4] <= d_i;
  end
  logic partial_q;
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) q_o[5] <= 1'b0;
    else begin
      q_o[5] <= d_i;
      partial_q <= d_i;
    end
  end

  always_latch if (en_i) q_o[6] = partial_q;
  always_ff @(posedge clk_i) if (en_i) mem[q_o[1:0]] <= d_i;
endmodule
