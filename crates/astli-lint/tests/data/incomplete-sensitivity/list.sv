// A process that waits for a list of signals is flagged where the hardware
// it describes reads more than the list names, once, with all it leaves out.
module lists (
  input  logic       clk_i,
  input  logic       a_i,
  input  logic       b_i,
  input  logic       c_i,
  input  logic       en_i,
  input  logic       d_i,
  output logic [3:0] y_o,
  output logic       q_o,
  output logic       ff_o,
  output logic [6:0] ok_o
);
  // What it reads and what it lists differ by `b_i`.
  always @(a_i) y_o[0] = a_i & b_i;

  // Several.
  always @(a_i) begin
    y_o[1] = a_i & b_i;
    y_o[2] = a_i | c_i;
  end

  // A condition is read too.
  always @(a_i or b_i) begin
    if (en_i) y_o[3] = a_i;
    else y_o[3] = b_i;
  end

  // A latch that misses its data follows it while it is open, though the
  // simulation does not.
  always @(en_i) if (en_i) q_o <= d_i;

  // Each of these names all it reads.
  always @(a_i or b_i) ok_o[0] = a_i & b_i;
  always @(a_i, b_i) ok_o[1] = a_i & b_i;
  always @(a_i ^ b_i) ok_o[2] = a_i ^ b_i;
  always @(en_i or d_i) if (en_i) ok_o[3] = d_i;
  always @* ok_o[4] = a_i & b_i;
  always_comb ok_o[5] = a_i & b_i;

  // What it writes itself is no signal to wait for.
  logic t;
  always @(a_i or b_i) begin
    t = a_i;
    t = t & b_i;
    ok_o[6] = t;
  end

  // A register waits for its clock alone.
  always @(posedge clk_i) ff_o <= d_i;

  // What only simulation reads makes no hardware.
  always @(a_i) $display("%b %b", a_i, b_i);
endmodule
