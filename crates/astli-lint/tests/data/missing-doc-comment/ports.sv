// Each parameter of the port list is documented above it, at the end of
// its line after its comma, or not at all.

/// Counts enabled cycles.
module counter #(
  /// Counter width in bits.
  parameter int unsigned Width = 8,
  parameter int unsigned Step = 1, /// How far one cycle counts.
  parameter int unsigned Reset = 0,  // a plain comment is no doc comment
  /// A comment above the first of several documents that one alone.
  parameter int A = 1, B = 2,
  int C = 3, /// a trailing doc comment documents its own name
  /** A block comment is no doc comment. */
  parameter int D = 4,
  /// The kind carries to the elements after it.
  localparam int L = Width + 1, M = 2,
  parameter type T = logic
) (
  input logic clk_i
);
  parameter int NotSettable = 1;
endmodule

module undocumented;
endmodule
