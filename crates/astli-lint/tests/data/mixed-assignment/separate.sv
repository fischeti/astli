// One way of writing each variable is fine, in one block or across blocks:
// two processes writing one variable are `multiple-drivers`, not this rule.
module separate (
  input  logic       clk_i,
  input  logic [3:0] d_i,
  output logic [3:0] q_o
);
  logic [3:0] a, b, c, d;
  struct packed { logic x; logic y; } st;

  always @(posedge clk_i) begin
    a <= d_i;
    b = d_i;
    c <= b;
    d = a;
  end

  always_ff @(posedge clk_i) begin
    q_o <= c;
    q_o <= d;
  end

  always @(posedge clk_i) begin
    a = d_i;
  end

  // A loop's counter in its header is no statement.
  always_comb begin
    for (int i = 0; i < 4; i++) begin
      b[i] = d_i[i];
    end
    for (int i = 0; i < 4; i++) begin
      c[i] = d_i[i];
    end
  end

  // The name of the variable written, not one written through it.
  always @(posedge clk_i) begin
    d[a] <= 1'b1;
    a = d_i;
  end

  // A member may be a field of the object a handle holds, so it is not a
  // write of the variable.
  always @(posedge clk_i) begin
    st.x = 1'b1;
    st.y <= 1'b0;
    st <= '0;
  end
endmodule
