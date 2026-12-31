// Bits are told apart, and a loop is followed: only what is read of the bits
// assigned later counts.
module parts #(parameter int N = 4) (
  input  logic [N-1:0] a_i,
  input  logic [1:0]   at_i,
  output logic [N-1:0] y_o, p_o, m_o,
  output logic         s_o, t_o
);
  typedef struct packed { logic valid; logic [3:0] data; } entry_t;
  entry_t s, t;
  logic [N:0] chain, back;

  // Each bit reads the one before it.
  always_comb begin
    chain[0] = 1'b0;
    for (int i = 0; i < N; i++) begin
      y_o[i]     = chain[i];
      chain[i+1] = chain[i] | a_i[i];
    end
  end

  // Each bit reads the next, which the loop assigns after it.
  always_comb begin
    back[N] = 1'b0;
    for (int i = 0; i < N; i++) begin
      back[i] = back[i+1] | a_i[i];
    end
    p_o = back[N-1:0];
  end

  // One member from another.
  always_comb begin
    s.valid = a_i[0];
    s_o     = s.valid;
    s.data  = {4{s.valid}};
  end

  always_comb begin
    t.data  = {4{t.valid}};
    t.valid = a_i[0];
    t_o     = ^t.data;
  end

  // A default for all of it, then one bit by its index.
  always_comb begin
    m_o       = '0;
    m_o[at_i] = a_i[0] ^ m_o[0];
  end
endmodule
