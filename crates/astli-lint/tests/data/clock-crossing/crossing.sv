// Data that goes from one clock to another, once for each register it comes
// from and clock it goes to. Only one bit through two flops in a row, with
// nothing else reading the first, is safe by itself.
module two_flops (
  input  logic clk_i,
  input  logic d_i,
  output logic q_o
);
  logic first_q;
  always_ff @(posedge clk_i) {q_o, first_q} <= {first_q, d_i};
endmodule

module top (
  input  logic       clk_a_i,
  input  logic       clk_b_i,
  input  logic       rst_i,
  input  logic       d_i,
  input  logic [3:0] bus_i,
  output logic       q_o
);
  // As an input of the top, whose clock is not known.
  logic input_q;
  always_ff @(posedge clk_b_i) input_q <= d_i;

  // Taken by two registers, through logic.
  logic direct_q, one_q, other_q;
  always_ff @(posedge clk_a_i) direct_q <= d_i;
  always_ff @(posedge clk_b_i) one_q <= direct_q ^ input_q;
  always_ff @(posedge clk_b_i) other_q <= ~direct_q;

  // Through two flops: in one register, in two, and in two that reset.
  logic good_q, synced, first_q, second_q, reset_first_q, reset_second_q;
  always_ff @(posedge clk_a_i) good_q <= d_i;
  two_flops i_sync (.clk_i(clk_b_i), .d_i(good_q), .q_o(synced));
  always_ff @(posedge clk_b_i) first_q <= good_q;
  always_ff @(posedge clk_b_i) second_q <= first_q;
  always_ff @(posedge clk_b_i) begin
    if (rst_i) begin
      reset_first_q  <= 1'b0;
      reset_second_q <= 1'b0;
    end else begin
      reset_first_q  <= good_q;
      reset_second_q <= reset_first_q;
    end
  end

  // The first flop read by logic beside the second.
  logic early_q, early_first_q, early_second_q, rise_q;
  always_ff @(posedge clk_a_i) early_q <= d_i;
  always_ff @(posedge clk_b_i) early_first_q <= early_q;
  always_ff @(posedge clk_b_i) early_second_q <= early_first_q;
  always_ff @(posedge clk_b_i) rise_q <= early_first_q & ~early_second_q;

  // Logic of two bits in front of the flops, which can glitch.
  logic left_q, right_q, both;
  always_ff @(posedge clk_a_i) left_q <= d_i;
  always_ff @(posedge clk_a_i) right_q <= ~d_i;
  two_flops i_sync_both (.clk_i(clk_b_i), .d_i(left_q & right_q), .q_o(both));

  // A bus through two flops, whose bits arrive apart.
  logic [3:0] bus_q, bus_first_q, bus_second_q;
  always_ff @(posedge clk_a_i) bus_q <= bus_i;
  always_ff @(posedge clk_b_i) bus_first_q <= bus_q;
  always_ff @(posedge clk_b_i) bus_second_q <= bus_first_q;

  // Held while a synchronized request loads it, and read by an enable.
  logic [3:0] held_q, loaded_q;
  always_ff @(posedge clk_a_i) held_q <= bus_i;
  always_ff @(posedge clk_b_i) if (synced) loaded_q <= held_q;
  logic enable_q, enabled_q;
  always_ff @(posedge clk_a_i) enable_q <= d_i;
  always_ff @(posedge clk_b_i) if (enable_q) enabled_q <= input_q;

  // A divided clock is its own clock's.
  logic half_q, slow_q;
  always_ff @(posedge clk_b_i) half_q <= ~half_q;
  always_ff @(posedge half_q) slow_q <= input_q;

  // What enables a latch left in an `always_comb` is no clock.
  logic latched, after_q;
  always_comb if (input_q) latched = second_q;
  always_ff @(posedge clk_b_i) after_q <= latched;

  // Waived at the register it comes from.
  logic waived_q, taken_q;
  (* astli_allow = "clock-crossing" *)
  always_ff @(posedge clk_a_i) waived_q <= d_i;
  always_ff @(posedge clk_b_i) taken_q <= waived_q;

  assign q_o = ^{one_q, other_q, second_q, reset_second_q, rise_q, both, bus_second_q,
                 loaded_q, enabled_q, slow_q, after_q, taken_q};
endmodule
