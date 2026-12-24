// Where a reset may be read: by a register, or a latch, that it resets, in
// a copy, an inverter or a port, as data that no logic changes, and by what
// only simulation runs. A synchronizer drives one from a register, and a scan
// test chooses one. What is computed for a signal nothing reads, as a loop's
// counter is once it ends, is no logic, and what does with one a process that
// is not lowered is not known.
module synchronize (
  input  logic clk_i,
  input  logic rst_ni,
  output logic rst_no
);
  logic [1:0] stage_q;
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) stage_q <= '0;
    else stage_q <= {stage_q[0], 1'b1};
  end
  assign rst_no = stage_q[1];
endmodule

module high (
  input  logic clk_i,
  input  logic rst_i,
  input  logic clear_i,
  input  logic d_i,
  output logic q_o
);
  always_ff @(posedge clk_i or posedge rst_i) begin
    if (rst_i || clear_i) q_o <= 1'b0;
    else q_o <= d_i;
  end
endmodule

module top (
  input  logic       clk_i,
  input  logic       rst_ni,
  input  logic       scan_i,
  input  logic       scan_rst_ni,
  input  logic       en_i,
  input  logic       d_i,
  output logic [1:0] q_o,
  output logic       latch_o,
  output logic       seen_o,
  output logic       sync_o,
  output logic [3:0] looped_o,
  output logic [3:0] shifted_o
);
  typedef struct packed {
    logic rst_n;
    logic valid;
  } ctrl_t;
  ctrl_t ctrl;
  logic  synced_n, chosen_n, unused;

  synchronize u_sync (.clk_i, .rst_ni, .rst_no(synced_n));
  assign chosen_n = scan_i ? scan_rst_ni : synced_n;
  assign ctrl = '{rst_n: chosen_n, valid: d_i};
  high u_high (.clk_i, .rst_i(~ctrl.rst_n), .clear_i(ctrl.valid & en_i), .d_i, .q_o(q_o[0]));
  high u_copy (.clk_i, .rst_i(!rst_ni), .clear_i(en_i), .d_i, .q_o(q_o[1]));

  always_latch begin
    if (!rst_ni) latch_o = 1'b0;
    else if (en_i) latch_o = d_i;
  end
  always_ff @(posedge clk_i) seen_o <= rst_ni;
  always_ff @(posedge clk_i) begin
    if (rst_ni == 0) sync_o <= 1'b0;
    else if (en_i) sync_o <= d_i;
  end

  assign unused = ^{d_i, rst_ni};
  always_comb begin
    looped_o = '0;
    for (int i = 0; i < 4; i++) begin
      if (i == int'(d_i) && rst_ni) looped_o[i] = 1'b1;
      while (looped_o[i] && en_i) looped_o[i] = d_i;
    end
  end
  integer i;
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) shifted_o <= '0;
    else if (en_i) for (i = 0; i < 4; i = i + 1) shifted_o[i] <= looped_o[i];
  end
  always @(posedge clk_i) if (rst_ni && en_i) $display("enabled");
  assert property (@(posedge clk_i) disable iff (!rst_ni) en_i |-> d_i);
endmodule
