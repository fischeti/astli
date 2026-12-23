// What waits for an edge: a register for each part written on the same
// paths, those paths its enable. An asynchronous reset is found by what the
// process does at the level its edge leads to, however it is tested; a
// synchronous one stays a mux. What the reset leaves alone holds while it is
// on, and a blocking assignment is seen by the statements after it.
module top (
  input logic clk_i, rst_ni, rst_i, clr_i, en_i, sel_i,
  input logic [7:0] a_i, b_i,
  output logic [7:0] plain_o, enabled_o, sync_o, async_o, high_o, cleared_o,
  output logic [7:0] unreset_o, split_o, blocked_o, held_o, swapped_o, last_o,
  output logic [7:0] delayed_o, only_reset_o,
  output logic falling_o, seen_o
);
  localparam logic [7:0] INIT = 8'h5a;

  always_ff @(posedge clk_i) plain_o <= a_i;
  always_ff @(negedge clk_i) falling_o <= a_i[0];
  always_ff @(posedge clk_i) if (en_i) enabled_o <= sel_i ? a_i : b_i;
  always_ff @(posedge clk_i)
    if (!rst_ni) sync_o <= '0;
    else if (en_i) sync_o <= a_i;

  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) async_o <= INIT;
    else if (en_i) async_o <= a_i;
  always @(posedge rst_i, posedge clk_i)
    if (rst_i) high_o <= '1;
    else high_o <= a_i;
  always_ff @(posedge clk_i or negedge rst_ni)
    if (clr_i || !rst_ni) cleared_o <= '0;
    else cleared_o <= a_i;

  // Without a reset beside one that has it, always and on one path.
  always_ff @(posedge clk_i or negedge rst_ni)
    if (~rst_ni) begin
      split_o[3:0] <= 4'h3;
      only_reset_o <= 8'h11;
    end else begin
      unreset_o <= a_i;
      split_o <= b_i;
      if (en_i) held_o <= a_i;
    end

  // The two halves have an enable each, and what is blocking is a register
  // too.
  always_ff @(posedge clk_i) begin
    blocked_o = a_i ^ b_i;
    seen_o <= blocked_o[0] & en_i;
    if (sel_i) swapped_o[3:0] <= swapped_o[7:4];
    if (en_i) swapped_o[7:4] <= sel_i ? swapped_o[3:0] : a_i[3:0];
  end

  // The last assignment wins, and a nonblocking one over any before.
  always_ff @(posedge clk_i) begin
    last_o <= a_i;
    if (sel_i) last_o[5:2] <= b_i[3:0];
    if (en_i) last_o <= '0;
  end
  always_ff @(posedge clk_i) delayed_o <= #1 a_i;
endmodule
