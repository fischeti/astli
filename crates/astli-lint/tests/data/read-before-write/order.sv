// A variable read before the `always_comb` assigns it is the value of the
// run before: in simulation, not in the hardware.
module order (
  input  logic       a_i, b_i, en_i,
  input  logic [1:0] at_i,
  output logic       y_o, z_o, v_o, w_o, c_o, n_o, l_o,
  output logic [3:0] x_o
);
  logic t, u, v, w, late, n, l;
  logic [3:0] x;

  function automatic logic with_late(logic in);
    return in & late;
  endfunction

  // The wrong order.
  always_comb begin
    y_o = t;
    t   = a_i;
  end

  // The right one.
  always_comb begin
    u   = a_i;
    z_o = u;
  end

  // On one path only.
  always_comb begin
    v_o = 1'b0;
    if (en_i) v_o = v;
    v = b_i;
  end

  // What another process assigns is waited for.
  always_comb w = a_i;
  always_comb w_o = w;

  // In a function it calls.
  always_comb begin
    c_o  = with_late(a_i);
    late = b_i;
  end

  // A nonblocking assignment is one after the read, wherever it stands.
  always_comb begin
    n   <= a_i;
    n_o = n;
  end

  // Left unassigned on a path, it is a latch, for `inferred-latch`.
  always_comb begin
    if (en_i) l = a_i;
    l_o = l;
  end

  // Bits an index picks, all of them assigned later.
  always_comb begin
    x_o = {3'b0, x[at_i]};
    x   = {4{a_i}};
  end
endmodule
