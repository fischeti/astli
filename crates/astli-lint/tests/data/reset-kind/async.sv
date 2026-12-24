// option: kind async
// A register that waits for its clock alone and is given a constant by a
// signal that resets another register asynchronously, in this module or
// around it. A signal that resets none so may as well be an enable, and a
// value that is no constant is data.
module only_sync (
  input  logic clk_i,
  input  logic clear_ni,
  input  logic en_i,
  input  logic d_i,
  output logic q_o
);
  always_ff @(posedge clk_i) begin
    if (!clear_ni) q_o <= 1'b0;
    else if (en_i) q_o <= d_i;
  end
endmodule

module top (
  input  logic       clk_i,
  input  logic       rst_ni,
  input  logic       init_i,
  input  logic       en_i,
  input  logic       d_i,
  output logic [2:0] q_o,
  output logic       async_o,
  output logic       other_o,
  output logic       only_o,
  output logic       latch_o
);
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) async_o <= 1'b0;
    else async_o <= d_i;
  end
  only_sync u_reset (.clk_i, .clear_ni(rst_ni), .en_i, .d_i, .q_o(q_o[0]));
  always_ff @(posedge clk_i) begin
    if (rst_ni == 0) begin
      q_o[1] <= 1'b1;
      q_o[2] <= 1'b0;
    end else begin
      q_o[1] <= d_i;
      q_o[2] <= en_i;
    end
  end
  always_ff @(posedge clk_i) begin
    if (!rst_ni) only_o <= 1'b0;
  end

  always_ff @(posedge clk_i) begin
    if (init_i) other_o <= 1'b0;
    else other_o <= d_i;
  end
  always_latch begin
    if (!rst_ni) latch_o = 1'b0;
    else if (en_i) latch_o = d_i;
  end
endmodule
