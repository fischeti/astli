// A `case` with no `default` leaves what its items assign as it was for a
// value no item matches, unless something before it assigned it already;
// one whose items match every value leaves nothing, and its `default` is
// never taken. An item that does not assign leaves it too, `default` among
// them. A `unique` or `priority` case says some item matches; a selector
// too wide to count, or a label sema cannot evaluate, may be matched in
// full.
module case_paths (
  input  logic [1:0]  s_i,
  input  logic [31:0] w_i,
  input  logic        d_i,
  output logic        a_o,
  output logic        b_o,
  output logic        c_o,
  output logic        e_o,
  output logic        f_o,
  output logic        g_o,
  output logic        h_o,
  output logic        k_o,
  output logic        m_o
);
  typedef enum logic [1:0] {Idle, Busy, Done} state_e;
  state_e st;
  assign st = state_e'(s_i);

  always_comb begin
    case (s_i)
      2'b00: a_o = d_i;
      2'b01: a_o = !d_i;
    endcase
  end

  always_comb begin
    b_o = 1'b0;
    case (s_i)
      2'b00: b_o = d_i;
      2'b01: b_o = !d_i;
    endcase
  end

  always_comb begin
    case (s_i)
      2'b00, 2'b11: c_o = d_i;
      2'b01, 2'b10: c_o = !d_i;
    endcase
  end

  always_comb begin
    case (st)
      Idle:       e_o = d_i;
      Busy, Done: e_o = !d_i;
    endcase
  end

  always_comb begin
    case (s_i)
      2'b00:   f_o = d_i;
      default: ;
    endcase
  end

  always_comb begin
    case (s_i)
      2'b00:   g_o = d_i;
      2'b01:   ;
      default: g_o = !d_i;
    endcase
  end

  always_comb begin
    unique case (s_i)
      2'b00: h_o = d_i;
      2'b01: h_o = !d_i;
    endcase
  end

  always_comb begin
    case (st)
      Idle:    m_o = d_i;
      Busy:    m_o = !d_i;
      Done:    m_o = 1'b0;
      default: ;
    endcase
  end

  always_comb begin
    case (w_i)
      32'd0: k_o = d_i;
      32'd1: k_o = !d_i;
    endcase
  end
endmodule
