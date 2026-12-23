// A construct whose ends a macro or a header placed together has the span
// between them there; one whose ends stand apart has its first token alone.
`define FF(Q, D) always_ff @(posedge clk) begin Q <= D; end
`define LEAF(NAME) leaf NAME (.a(x), .q(y))
`define BODY begin q[2] <= x; end
`define CLOSE )
`define TYPE leaf

module leaf (input logic a, output logic q);
  assign q = a;
endmodule

module top (input logic clk, input logic x, output logic [3:0] q);
  logic y;
  `FF(q[0], x)
  `LEAF(u_written);
  always_ff @(posedge clk) begin
    q[1] <= x;
  end
  always_ff @(posedge clk) `BODY
  leaf u_closed (.a(x), .q(y) `CLOSE;
  `TYPE u_typed (.a(x), .q(y));
  `include "placed.svh"
endmodule
