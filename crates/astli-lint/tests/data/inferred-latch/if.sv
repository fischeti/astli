// An `if` without an `else` leaves what its branch assigns as it was when
// its condition is false, unless something before it assigned it already.
// A `unique` or `priority` chain says a branch is always taken, a
// `unique0` one does not; an `if` on a parameter takes the branch the
// defaults decide. Only `always_comb` and `always @*` are combinational.
module if_paths #(
  parameter bit Enable = 1'b1
) (
  input  logic       en_i,
  input  logic       sel_i,
  input  logic [1:0] d_i,
  output logic       a_o,
  output logic       b_o,
  output logic       c_o,
  output logic       e_o,
  output logic       f_o,
  output logic       g_o,
  output logic       h_o,
  output logic       k_o,
  output logic       m_o,
  output logic       n_o
);
  always_comb begin
    if (en_i) a_o = d_i[0];
  end

  always_comb begin
    if (en_i) b_o = d_i[0];
    else      b_o = d_i[1];
  end

  always_comb begin
    if (en_i) begin
      if (sel_i) c_o = d_i[0];
    end else begin
      c_o = d_i[1];
    end
  end

  always_comb begin
    e_o = 1'b0;
    if (en_i) e_o = d_i[0];
  end

  always_comb begin
    unique if (en_i) f_o = d_i[0];
    else if (sel_i)  f_o = d_i[1];
  end

  always_comb begin
    unique0 if (en_i) g_o = d_i[0];
    else if (sel_i)   g_o = d_i[1];
  end

  always_comb begin
    if (Enable) h_o = d_i[0];
  end

  always @* begin
    if (en_i) k_o = d_i[0];
  end

  always @(en_i or d_i) begin
    if (en_i) m_o = d_i[0];
  end

  always_latch begin
    if (en_i) n_o = d_i[0];
  end
endmodule
