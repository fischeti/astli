// Alignment padding and wrapped expression lines can look like indentation.
module aligned_rows #(
  parameter int First=1,
  // Shares the previous parameter's type.
  Second=2
) (
  input logic outside_i,
  // Shares the previous port's direction.
  logic shared_i,
  // Inputs
    input logic [7:0] a_i,
    input logic ready_i,
  input logic valid_i
);
  // The call's arguments are deeper than the statement.
  assign out = check(
      a_i, valid_i
  );
endmodule

// Bare names in non-ANSI headers use ordinary formatting.
module bare_ports (
  // Inputs
    a,
    b,
  // Output
    q
);
  input a, b;
  output q;
endmodule

// Rows without prefixes use ordinary formatting even with a deeper first row.
module implicit_rows #(
  // Buffer depths
    ReadDepth=8,
  WriteDepth=4
) (
  // Clocks
    logic clk_i,
  logic rst_ni
);
endmodule
