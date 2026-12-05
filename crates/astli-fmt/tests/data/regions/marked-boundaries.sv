// A region can contain one parameter or end before a different kind of item.
interface bus_if #(
// > Width
parameter int DataWidth=32,

// > Options
parameter bit Enabled=1'b1
);
// > Controls
logic valid;
logic ready;
localparam int ByteCount=DataWidth/8;
`ifdef CONFIG
// > Configured
logic selected;
`else
logic fallback;
`endif
logic idle;

  // > Data
logic [DataWidth-1:0] payload;

  // Status
     logic busy;
  logic done;

// A flat explanation.
logic flag; // > Inline
// >
logic empty_marker;
// >Missing space
logic missing_space;
// > Empty section
// > Last declaration
int count;
endinterface

// An explicit heading does not group procedural statements or connections.
module other;
initial begin
// > Stimulus
a = 0;
b = 1;
end
child u_child (
// > Data
.a_i(a),
.b_i(b)
);
endmodule

// A boundary can share an input line with the last grouped declaration.
module compact (
// > Output
output logic q);
// > Temporary
logic t; assign q = t;
endmodule

// Indentation-based and marked sections can nest in either order.
module mixed_nested;
  // Manual parent
    // > Marked child
  logic a;
  // > Marked parent
    // Manual child
      logic b;

  logic outside;
endmodule

// An ordinary heading can separate an empty section from the next marker.
module empty_then_manual;
    // > Empty
  // Manual heading
    // > Child
logic data;
endmodule

// A blank line ends the section even before a row with empty leading cells.
module continuation_rows #(
  // > Defaults
  parameter int Base=1,

  Limit=2
) (
  // > Inputs
  input logic data_i,

  enable_i
);
endmodule

// A trailing heading can end a section even if it has no declarations.
module trailing_heading;
// > Signals
logic data;
// > Empty
endmodule

// Explanations stay inside the marked section before and between declarations.
module marked_explanation (
  // > Clocks
  // Both clocks come from the PLL.
  /* The bus clock is divided. */
  input logic core_clk_i,
  // This clock also drives the peripheral.
  input logic bus_clk_i,
  // > Resets
  // Reset is active low.
  input logic rst_ni,

  output logic busy_o
);
endmodule
