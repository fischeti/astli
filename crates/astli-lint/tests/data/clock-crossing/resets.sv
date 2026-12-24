// An asynchronous reset that a register of another clock drives, whose
// release no clock edge times. Only the flops of a synchronizer may take it.
module two_flops (
  input  logic clk_i,
  input  logic rst_ni,
  output logic rst_no
);
  logic first_q;
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) first_q <= 1'b0;
    else first_q <= 1'b1;
  end
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) rst_no <= 1'b0;
    else rst_no <= first_q;
  end
endmodule

module top (
  input  logic       clk_a_i,
  input  logic       clk_b_i,
  input  logic       rst_ni,
  input  logic [3:0] d_i,
  output logic       q_o
);
  // By an input of the top, whose clock is not known.
  logic clear_q;
  always_ff @(posedge clk_a_i or negedge rst_ni) begin
    if (!rst_ni) clear_q <= 1'b0;
    else clear_q <= 1'b1;
  end

  // Two registers reset by it, through a gate.
  logic wide_rst_n;
  assign wide_rst_n = clear_q & rst_ni;
  logic [3:0] wide_q, other_q;
  always_ff @(posedge clk_b_i or negedge wide_rst_n) begin
    if (!wide_rst_n) wide_q <= '0;
    else wide_q <= d_i;
  end
  always_ff @(posedge clk_b_i or negedge clear_q) begin
    if (!clear_q) other_q <= '0;
    else other_q <= wide_q;
  end

  // Through a synchronizer, of two registers or of one, and a register that
  // takes what comes out.
  logic synced_n;
  logic [2:0] shift_q;
  logic [3:0] good_q, shifted_q;
  two_flops i_sync (.clk_i(clk_b_i), .rst_ni(clear_q), .rst_no(synced_n));
  always_ff @(posedge clk_b_i or negedge clear_q) begin
    if (!clear_q) shift_q <= '0;
    else shift_q <= {shift_q[1:0], 1'b1};
  end
  always_ff @(posedge clk_b_i or negedge synced_n) begin
    if (!synced_n) good_q <= '0;
    else good_q <= d_i;
  end
  always_ff @(posedge clk_b_i or negedge shift_q[2]) begin
    if (!shift_q[2]) shifted_q <= '0;
    else shifted_q <= d_i;
  end

  // One flop alone synchronizes nothing, and gives a reset of its clock that
  // is no better.
  logic lone_clear_q, lone_q, reset_q;
  always_ff @(posedge clk_a_i or negedge rst_ni) begin
    if (!rst_ni) lone_clear_q <= 1'b0;
    else lone_clear_q <= 1'b1;
  end
  always_ff @(posedge clk_b_i or negedge lone_clear_q) begin
    if (!lone_clear_q) lone_q <= 1'b0;
    else lone_q <= 1'b1;
  end
  always_ff @(posedge clk_b_i or negedge lone_q) begin
    if (!lone_q) reset_q <= 1'b0;
    else reset_q <= d_i[0];
  end

  assign q_o = ^{other_q, good_q, shifted_q, reset_q};
endmodule
