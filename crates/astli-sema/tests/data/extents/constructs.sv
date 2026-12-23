// A process runs from its keyword to the end of its body, and an instance
// from its definition's name to its closing `)`: an attribute, a label and
// an instantiation's `;` are outside.
module leaf #(parameter int W = 1) (input logic a, output logic q);
  assign q = a;
endmodule

module top (input logic clk, input logic [7:0] b, output logic [7:0] q);
  logic x, y, z;

  (* keep *) always_ff @(posedge clk) begin
    q <= b;
  end
  always_comb x = b[0];
  initial begin : start
    $display("start");
  end : start
  final $display("done");

  held: assert property (@(posedge clk) x |-> y) else $error("not held");
  now: assert final (x || y);
  (* keep *) assert property (@(posedge clk) x);
  (* keep *) inner: assert property (@(posedge clk) y);
  (* keep *) assert final (x);

  (* keep *) leaf #(
      .W(2)
  ) u_leaf (
      .a(x),
      .q(y)
  );
  // Each of a list starts at the one name they share.
  leaf u_first (x, y), u_second [1:0] (.a(y), .q());
  and #1 (z, x, y), g (z, y, x);
  (* keep *) or (z, x, y);
endmodule
