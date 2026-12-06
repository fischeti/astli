// A `genvar` declared apart from its loop and used by no loop header is
// reported. One a loop uses, or declares in its own header, is not: that
// one is the loop's, and its body may leave it unread.
module m #(
  parameter int N = 4
) (
  input  logic [N-1:0] a,
  output logic [N-1:0] y
);
  genvar g, h;
  genvar spare;
  genvar unused_g;

  for (g = 0; g < N; g++) begin : gen_each
    assign y[g] = a[g];
  end

  for (genvar i = 0; i < 2; i++) begin : gen_copies
    logic x;
  end

  generate
    for (h = 0; h < 1; h = h + 1) begin : gen_old
      logic x;
    end
  endgenerate
endmodule

package p;
  genvar pkg_g;
endpackage
