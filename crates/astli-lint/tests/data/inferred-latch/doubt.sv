// Where sema is in doubt, a path assigns. A variable declared in the
// process is its own, held by no latch outside it. A call writes the
// arguments its outputs are given; one to a subroutine sema does not know
// may write any of them, which is no write to report. A task that assigns
// a variable from inside may assign it on any path that calls it; what a
// function assigns to its own variables is no write of the caller's. A
// `break` leaves the path, which may assign anything.
module doubt_paths (
  input  logic       en_i,
  input  logic [3:0] d_i,
  output logic       a_o,
  output logic       b_o,
  output logic       c_o,
  output logic       e_o,
  output logic [1:0] f_o,
  output logic       g_o,
  output logic [3:0] h_o
);
  task automatic pick(input logic [3:0] d, output logic q);
    q = d[0];
  endtask

  always_comb begin
    logic tmp;
    if (en_i) tmp = d_i[0];
    a_o = d_i[1];
  end

  always_comb begin
    pick(d_i, b_o);
  end

  always_comb begin
    if (en_i) pick(d_i, c_o);
  end

  always_comb begin
    unknown_pkg::pick(d_i, e_o);
    if (en_i) e_o = d_i[1];
  end

  always_comb begin
    for (int i = 0; i < 4; i++) begin
      if (d_i[i]) begin
        f_o = 2'(i);
        break;
      end
      f_o = 2'd0;
    end
  end

  task automatic set_g();
    g_o = d_i[2];
  endtask

  always_comb begin
    if (en_i) g_o = 1'b0;
    else set_g();
  end

  function automatic logic [3:0] swap(input logic [3:0] d);
    logic [3:0] q;
    q = {d[1:0], d[3:2]};
    return q;
  endfunction

  always_comb begin
    if (en_i) h_o = swap(d_i);
  end
endmodule
