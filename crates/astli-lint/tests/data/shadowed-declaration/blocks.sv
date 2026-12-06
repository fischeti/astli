// A declaration in a block, a generate block, a loop or a subroutine hides
// a net, variable, parameter or genvar of the same name in a scope around it,
// in the same definition. The write meant for the outer one goes to the
// inner.
module blocks #(
  parameter int Width = 4
) (
  input  logic [3:0] a,
  output logic [3:0] y
);
  logic [3:0] tmp;
  logic [3:0] other;
  int         count;
  genvar      g;

  always_comb begin
    logic [3:0] tmp;
    tmp = a;
  end

  always_comb begin : named
    logic [3:0] other;
    other = a;
    begin
      logic [3:0] other;
      other = ~a;
    end
  end

  always_comb begin
    for (int count = 0; count < 2; count++) begin
      y[count] = a[count];
    end
  end

  if (Width > 0) begin : gen_blk
    logic [3:0] tmp;
    assign tmp = a;
    localparam int Width = 2;
  end

  for (g = 0; g < 2; g++) begin : gen_loop
    for (genvar h = 0; h < 2; h++) begin : gen_inner
      logic [3:0] tmp;
    end
  end

  function automatic logic [3:0] f(input logic [3:0] x);
    logic [3:0] tmp;
    tmp = x;
    return tmp;
  endfunction

  assign y = tmp ^ f(other) ^ count;
endmodule
