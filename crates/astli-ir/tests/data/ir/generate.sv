// A module's generate blocks are flattened into it, each signal and
// instance named through them. A name reaches out of a block, and into
// one by its index. An arm that is not built leaves nothing, and a
// construct sema cannot decide is one node that may use whatever its arms
// name.
module leaf #(parameter int I = 0) (input logic a, output logic y);
  assign y = a;
endmodule

module top (input logic [2:0] a, output logic [2:0] y, output logic z);
  logic [2:0] shared;
  for (genvar i = 0; i < 3; i++) begin : gen_bit
    logic local_bit;
    if (i == 0) begin
      assign local_bit = a[i];
    end else begin : gen_rest
      assign local_bit = a[i] ^ gen_bit[i-1].local_bit;
    end
    leaf #(.I(i / 2)) u_leaf (.a(local_bit), .y(shared[i]));
  end
  if (0) begin : gen_off
    assign z = 1'b1;
  end else begin : gen_on
    assign z = gen_bit[2].local_bit;
  end
  if (a[0]) begin : gen_unknown
    logic inner;
    assign inner = shared[1];
    assign y = {3{inner}};
  end
endmodule
