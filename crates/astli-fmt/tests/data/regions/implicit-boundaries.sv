// An empty heading can precede a fold, and a single dedent can close two folds.
module bounds #(
  // Defaults

  // Bus
      // Widths
          parameter int DataWidth=32,
          parameter int AddrWidth=16,
  parameter bit Enable=1'b1
) (
  input logic clk_i,
  // Outputs
    output logic [DataWidth-1:0] data_o,
    output logic valid_o
);
logic outside;
endmodule
