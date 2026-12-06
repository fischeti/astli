// A group a blank line sets apart folds when a comment heads it, from the
// heading to its last item.
module bridge #(
  // Widths
  parameter int AddrWidth = 32,
  parameter int DataWidth = 32
) (
  // Clocks and resets
  input logic clk_i,
  input logic rst_ni, // a comment ending a line heads nothing

  // AXI write address
  // and write data
  input  logic [AddrWidth-1:0] awaddr_i,
  input  logic                 awvalid_i,
  output logic                 awready_o,
  // A heading needs a blank line before it, so this one is a comment.
  input  logic [DataWidth-1:0] wdata_i,

  output logic irq_o
`ifdef DEBUG
  ,
  // Debug
  output logic trace_o,
  output logic halted_o
`endif
);
  // State
  logic busy_q, busy_d;
  logic done_q;

  // A comment a blank line follows heads nothing.

  logic idle;

  // Sequential logic
  always_ff @(posedge clk_i) begin
    busy_q <= busy_d;
  end

  always_comb begin
    // Defaults
    busy_d = busy_q;
    idle = 1'b0;

    if (awvalid_i) busy_d = 1'b1;
  end

  child u_child (
    // Inputs
    .clk_i,
    .rst_ni,

    .irq_o
  );
endmodule
