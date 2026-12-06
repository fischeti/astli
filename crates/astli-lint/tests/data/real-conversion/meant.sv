// What says the rounding is meant, or rounds nothing, is silent: a cast,
// `$rtoi`, `$floor` and `$ceil`, a constant whose value is whole, a real
// given to a real, a real compared with an integer, and what a branch a
// constant condition rules out holds.
module top #(parameter bit Real = 1'b0) (output logic [7:0] y_o);
  real r = 2.5;
  real q;
  logic [7:0] a, b, c, d;
  logic same;
  localparam int Whole = 2.0;
  localparam int Million = 1e6;

  always_comb begin
    a = int'(r);
    b = $rtoi(r);
    c = $floor(r);
    d = $ceil(r / 2);
    q = r * 2;
    same = r == a;
    if (Real) y_o = r;
    else y_o = a;
  end
endmodule
