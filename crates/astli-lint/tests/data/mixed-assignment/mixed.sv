// A variable written with `=` and with `<=` in one block is reported once,
// at the first write that differs from how it was first written, in any
// kind of `always` block. A part of a variable and an element of a
// concatenation are the variable; a compound assignment and an increment
// are blocking.
module mixed (
  input  logic       clk_i,
  input  logic [3:0] d_i,
  output logic [3:0] q_o
);
  logic [3:0] r, s, t, u, v, w;
  logic [1:0] hi, lo;
  logic [3:0] mem [2];

  always @(posedge clk_i) begin
    r = d_i;
    r <= ~d_i;
    r <= d_i;
    r = d_i;
  end

  always_ff @(posedge clk_i) begin
    s <= d_i;
    s = ~d_i;
  end

  always_comb begin
    t = d_i;
    t[0] <= 1'b1;
  end

  always @(posedge clk_i) begin
    u += 1;
    {u[3:2], hi} <= d_i;
    mem[0] = d_i;
    mem[1] <= d_i;
    v++;
    v <= '0;
  end

  always @(d_i) begin
    w <= 4'd1;
    if (d_i == 0) w = 4'd2;
    else w <= 4'd3;
    lo = 2'd0;
  end

  assign q_o = r ^ s ^ t ^ u ^ v ^ w;
endmodule
