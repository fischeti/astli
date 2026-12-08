// The arms of a generate `if` may share a block name, and a hierarchical
// name through it reads whichever arm is built: each arm's `Depth`.
module arms #(
  parameter bit Deep = 1'b0
) (
  output logic [7:0] depth_o
);
  if (Deep) begin : g_cfg
    localparam int unsigned Depth = 16;
  end else begin : g_cfg
    localparam int unsigned Depth = 4;
  end

  assign depth_o = 8'(g_cfg.Depth);
endmodule
