// Each change is told where it is made, and not at what reads it.
module top (
  input  logic       clk_i,
  input  logic       rst_ni,
  input  logic       old_i,
  input  logic [3:0] wide_i,
  input  logic [3:0] a_i,
  output logic [3:0] reads_o,
  output logic       never_o,
  output logic [3:0] latched_o
);
  logic [3:0] value, moved_q, reset_q, edge_q, gone_q;
  assign value = a_i + 4'd1;
  assign reads_o = value ^ moved_q ^ reset_q ^ edge_q ^ gone_q ^ {4{old_i}};
  always_ff @(posedge clk_i) moved_q <= value;
  always_ff @(posedge clk_i) reset_q <= value;
  always_ff @(posedge clk_i) edge_q <= value;
  always_ff @(posedge clk_i) gone_q <= edge_q;
  assign never_o = &wide_i;
  always_ff @(posedge clk_i) latched_o <= a_i;
endmodule
// The new version.
module top (
  input  logic       clk_i,
  input  logic       rst_ni,
  input  logic       new_i,
  input  logic [4:0] wide_i,
  input  logic [3:0] a_i,
  output logic [3:0] reads_o,
  output logic       never_o,
  output logic [3:0] latched_o
);
  logic [3:0] value, moved_q, reset_q, edge_q;
  logic       added_q;
  assign value = a_i + 4'd2;
  assign reads_o = value ^ moved_q ^ reset_q ^ edge_q ^ {4{new_i & added_q}};
  always_ff @(posedge clk_i) moved_q <= value;
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) reset_q <= 4'd3;
    else reset_q <= value;
  always_ff @(negedge clk_i) edge_q <= value;
  always_ff @(posedge clk_i) added_q <= new_i;
  assign never_o = &wide_i[3:0];
  always_latch if (clk_i) latched_o = a_i;
endmodule
