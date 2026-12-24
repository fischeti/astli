// Which kind is right is the project's to say, so without `kind` neither is
// reported.
module resets (
  input  logic       clk_i,
  input  logic       rst_ni,
  input  logic       d_i,
  output logic [1:0] q_o
);
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) q_o[0] <= 1'b0;
    else q_o[0] <= d_i;
  end
  always_ff @(posedge clk_i) begin
    if (!rst_ni) q_o[1] <= 1'b0;
    else q_o[1] <= d_i;
  end
endmodule
