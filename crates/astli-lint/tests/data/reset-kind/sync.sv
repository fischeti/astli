// option: kind sync
// A register that waits for a reset's edge besides its clock's, in any kind
// of process, written or from a macro. One that waits for its clock alone,
// or for both of its edges, does not.
`define FF(q, d) always_ff @(posedge clk_i or negedge rst_ni) if (!rst_ni) q <= '0; else q <= (d);

module resets (
  input  logic       clk_i,
  input  logic       rst_ni,
  input  logic       rst_i,
  input  logic       d_i,
  output logic [5:0] q_o
);
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) q_o[0] <= 1'b0;
    else q_o[0] <= d_i;
  end
  always @(posedge clk_i or posedge rst_i) begin
    if (rst_i) q_o[1] <= 1'b0;
    else q_o[1] <= d_i;
  end
  `FF(q_o[2], d_i)

  always_ff @(posedge clk_i) begin
    if (!rst_ni) q_o[3] <= 1'b0;
    else q_o[3] <= d_i;
  end
  always_ff @(posedge clk_i or negedge clk_i) q_o[4] <= d_i;
  always_ff @(posedge clk_i) q_o[5] <= d_i;
endmodule
