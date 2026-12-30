// What is no register of the rising edge of one clock.
module top (
  input  logic       clk_a_i,
                     clk_b_i,
                     rst_ni,
  input  logic       en_i,
                     sel_i,
  input  logic [7:0] d_i,
  output logic [7:0] falling_o,
                     both_o,
                     divided_o,
                     gated_o,
                     glitch_o,
                     muxed_o,
                     crossed_o,
  output logic [7:0] latch_o,
                     held_o,
                     pulse_o,
                     chain_o,
  output logic [1:0] ripple_o,
  output logic       slow_o
);
  edges u_edges (
    .clk_i(clk_a_i),
    .d_i,
    .falling_o,
    .both_o
  );
  dividers u_dividers (
    .clk_i(clk_a_i),
    .rst_ni,
    .d_i,
    .slow_o,
    .ripple_o,
    .divided_o
  );
  gates u_gates (
    .clk_i(clk_b_i),
    .rst_ni,
    .en_i,
    .d_i,
    .gated_o,
    .glitch_o
  );
  two u_two (
    .clk_a_i,
    .clk_b_i,
    .rst_ni,
    .sel_i,
    .d_i,
    .muxed_o,
    .crossed_o
  );
  latches u_latches (
    .clk_i(clk_a_i),
    .en_i,
    .sel_i,
    .d_i,
    .latch_o,
    .held_o,
    .pulse_o,
    .chain_o
  );
endmodule

module edges (
  input  logic       clk_i,
  input  logic [7:0] d_i,
  output logic [7:0] falling_o,
                     both_o
);
  logic [7:0] rising;
  always_ff @(posedge clk_i) rising <= d_i;
  always_ff @(negedge clk_i) falling_o <= rising + d_i;
  assign both_o = clk_i ? rising : falling_o;
endmodule

// A register on a divided clock sees what the clock's own registers hold after
// their edge.
module dividers (
  input  logic       clk_i,
                     rst_ni,
  input  logic [7:0] d_i,
  output logic       slow_o,
  output logic [1:0] ripple_o,
  output logic [7:0] divided_o
);
  logic [7:0] fast;
  logic       half, quarter;
  assign ripple_o = {quarter, half};
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) begin
      slow_o <= 1'b0;
      fast   <= '0;
    end else begin
      slow_o <= ~slow_o;
      fast   <= fast + d_i;
    end
  end
  always_ff @(posedge slow_o or negedge rst_ni) begin
    if (!rst_ni) divided_o <= '0;
    else divided_o <= fast;
  end
  always_ff @(negedge clk_i or negedge rst_ni) begin
    if (!rst_ni) half <= 1'b0;
    else half <= ~half;
  end
  always_ff @(negedge half or negedge rst_ni) begin
    if (!rst_ni) quarter <= 1'b0;
    else quarter <= ~quarter;
  end
endmodule

// The second gate has no latch, so what enables it may rise while the clock is
// high.
module gates (
  input  logic       clk_i,
                     rst_ni,
                     en_i,
  input  logic [7:0] d_i,
  output logic [7:0] gated_o,
                     glitch_o
);
  logic open, on;
  always_latch if (!clk_i) open = en_i;
  wire gated = clk_i & open;
  always_ff @(posedge gated or negedge rst_ni) begin
    if (!rst_ni) gated_o <= '0;
    else gated_o <= gated_o + d_i;
  end
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) on <= 1'b0;
    else on <= en_i ^ on;
  end
  wire glitch = clk_i & on;
  always_ff @(posedge glitch or negedge rst_ni) begin
    if (!rst_ni) glitch_o <= '0;
    else glitch_o <= glitch_o ^ d_i;
  end
endmodule

module two (
  input  logic       clk_a_i,
                     clk_b_i,
                     rst_ni,
                     sel_i,
  input  logic [7:0] d_i,
  output logic [7:0] muxed_o,
                     crossed_o
);
  wire clk = sel_i ? clk_a_i : clk_b_i;
  always_ff @(posedge clk or negedge rst_ni) begin
    if (!rst_ni) muxed_o <= '0;
    else muxed_o <= muxed_o + 8'd1;
  end
  logic [7:0] sent, first;
  always_ff @(posedge clk_a_i) sent <= d_i;
  always_ff @(posedge clk_b_i) {crossed_o, first} <= {first, sent};
endmodule

// Open while the clock is high, whatever the clock does, and for a moment.
module latches (
  input  logic       clk_i,
                     en_i,
                     sel_i,
  input  logic [7:0] d_i,
  output logic [7:0] latch_o,
                     held_o,
                     pulse_o,
                     chain_o
);
  logic [7:0] master;
  always_latch if (clk_i) latch_o = d_i;
  always_latch if (en_i & sel_i) held_o = latch_o + 8'd1;
  always_latch if (!clk_i) master = d_i ^ chain_o;
  always_latch if (clk_i) chain_o = master;
  always_latch begin
    if (en_i) pulse_o[3:0] = d_i[3:0];
    if (sel_i) pulse_o[7:4] = pulse_o[3:0];
  end
endmodule
