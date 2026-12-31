// A register reads the value before its edge, and a process with a list may
// wait for what it assigns. A variable of the process itself, given a value
// before it is read, is a temporary. What a parameter turns off does not
// count.
module others #(parameter bit Early = 0) (
  input  logic clk_i, a_i,
  output logic q_o, r_o, y_o, z_o
);
  logic q, r, t;

  always_ff @(posedge clk_i) begin
    q_o <= q;
    q   <= a_i;
  end

  always @(a_i or r) begin
    r   <= a_i;
    r_o <= r;
  end

  always_comb begin
    automatic logic tmp;
    tmp = a_i;
    y_o = tmp;
  end

  always_comb begin
    z_o = 1'b0;
    if (Early) z_o = t;
    t = a_i;
  end
endmodule
