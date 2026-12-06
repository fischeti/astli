// A variable is assigned on a path where every bit of it is: a loop over
// its bits, whose select sema cannot evaluate, writes all of it, as do
// writes to each part in turn, or to all of it before a part. A part
// written on one path alone leaves that part, and only it, as it was.
module part_paths (
  input  logic       en_i,
  input  logic [3:0] d_i,
  output logic [3:0] a_o,
  output logic [3:0] b_o,
  output logic [3:0] c_o,
  output logic [3:0] e_o,
  output logic [1:0] f_o,
  output logic [1:0] g_o,
  output logic [3:0] h_o,
  output logic [3:0] k_o
);
  typedef struct packed {
    logic       valid;
    logic [2:0] data;
  } entry_t;
  entry_t entry_q, entry_d, other_d;
  assign entry_q = entry_t'(d_i);
  assign h_o = entry_d;
  assign k_o = other_d;

  always_comb begin
    for (int i = 0; i < 4; i++) begin
      a_o[i] = d_i[3 - i];
    end
  end

  always_comb begin
    b_o[1:0] = d_i[1:0];
    if (en_i) begin
      b_o[3:2] = d_i[3:2];
    end
  end

  always_comb begin
    c_o[1:0] = d_i[1:0];
    c_o[3:2] = d_i[3:2];
    if (en_i) c_o[3] = 1'b0;
  end

  always_comb begin
    entry_d = entry_q;
    if (en_i) entry_d.valid = 1'b0;
  end

  always_comb begin
    other_d.data = entry_q.data;
    if (en_i) other_d.valid = 1'b0;
  end

  always_comb begin
    {e_o, f_o} = {d_i, 2'b00};
    if (en_i) begin
      {f_o, g_o} = d_i;
    end else begin
      g_o = 2'b00;
    end
  end
endmodule
