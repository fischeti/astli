// The rest of what a process holds: variables of its own, assignments that
// compute with what they write, concatenations as targets, structs and
// arrays written in part, and the checks and messages that synthesis
// ignores, each a simulation node of its own beside the hardware.
module top (
  input logic clk, a, b,
  input logic [7:0] x, y,
  input logic signed [3:0] s,
  output logic [7:0] temporary, scoped, sum, mixed, low, high, checked,
  output logic signed [7:0] shifted,
  output logic [8:0] carry,
  output logic [15:0] packed_o,
  output logic [7:0] elements[3],
  output logic [7:0] counted, undefined
);
  typedef struct packed {
    logic valid;
    logic [2:0] id;
    logic [3:0] data;
  } word_t;
  word_t w, r;

  always_comb begin
    logic [7:0] t;
    automatic logic [7:0] u = x & y;
    t = x;
    t[0] = b;
    if (a) begin
      automatic logic v;
      v = ^t;
      t[7:4] = {4{v}};
    end
    temporary = t ^ u;
    scoped = {t[3:0], u[7:4]};
  end
  always_comb begin
    sum = x;
    sum += y;
    sum -= 8'd3;
    sum ^= 8'(s);
    mixed = x;
    mixed *= s;
    mixed |= 16'h0101;
    mixed <<= y[1:0];
    shifted = x;
    shifted >>>= 2;
    shifted /= s | 4'sd1;
    counted = x;
    counted++;
    if (a) --counted;
  end
  always_comb begin
    {high, low} = 16'(x) * y;
    {carry[8], carry[7:0]} = x + y;
  end
  always_comb begin
    w = '0;
    w.valid = a;
    w.data = x[3:0];
    if (w.valid) w.id = y[2:0];
    r = w;
    r.data[1] = ~w.data[1];
    packed_o = {w, r};
  end
  always_comb begin
    elements = '{default: x};
    elements[1] = y;
    elements[2][3:0] = elements[1][7:4];
  end

  // What a variable of a block that is automatic starts with is an `x`.
  always_comb begin
    automatic logic [7:0] unknown;
    if (b) unknown = y;
    undefined = unknown;
  end

  always_ff @(posedge clk) begin
    checked <= x;
    if (a) begin
      $display("x is %h", x);
      assert (y != x) else $error("equal: %h", y);
      checked[0] <= b;
    end
  end
  always_ff @(posedge clk) if (b) $display("nothing is written");
  always_ff @(posedge clk) begin
  end
endmodule
