// Functions and tasks, each inlined: of the module, of packages and of no
// module at all, their arguments, how they return, and what they read and
// write.
package pkg;
  localparam int unsigned Bias[2] = '{3, 5};
  typedef struct packed {
    logic valid;
    logic [6:0] data;
  } word_t;
  function automatic logic [7:0] mul2(logic [7:0] v);
    return {v[6:0], 1'b0} ^ (v[7] ? 8'h1b : 8'h0);
  endfunction
  function automatic logic [7:0] mul4(logic [7:0] v);
    mul4 = mul2(mul2(v));
  endfunction
  function automatic int unsigned power(logic [2:0] sel);
    return 2 ** (Bias[sel[0]] - 1) - 1;
  endfunction
  function automatic word_t pack(logic valid, logic [6:0] data = 7'h55);
    automatic word_t w = '0;
    w.valid = valid;
    if (valid) w.data = data;
    return w;
  endfunction
endpackage

function automatic logic [7:0] mirror(logic [7:0] v);
  foreach (v[i]) mirror[i] = v[7-i];
endfunction
function automatic logic [7:0] outermost(logic [7:0] v);
  return mirror(pkg::mul2(v));
endfunction

module top (
  input logic clk, a, b,
  input logic [7:0] x, y,
  input logic signed [3:0] s,
  output logic [7:0] assigned, defaulted, early, named, ones, looped,
  output logic [7:0] seen, high, low, swapped_x, swapped_y, stepped,
  output logic [7:0] chosen, raised, connected, outside,
  output logic signed [7:0] extended,
  output pkg::word_t packed_o,
  output logic [7:0] registered
);
  logic [7:0] shared;

  assign assigned = pkg::mul4(x) ^ pkg::mul2(y);
  assign outside = outermost(x) ^ mirror(y);
  assign defaulted = pkg::pack(a);
  assign packed_o = pkg::pack(.data(x[6:0]), .valid(b));
  assign raised = 8'(pkg::power(x[2:0])) + 8'(2 ** y[2:0]) + 8'(2 ** s);

  // It returns from a branch, from a loop, and at the end.
  function automatic logic [7:0] leave(input logic [7:0] v);
    if (v == 8'hff) return 8'h01;
    for (int i = 0; i < 8; i++) begin
      if (v[i]) return 8'(i);
      if (y[i]) continue;
      if (i == 5) return 8'h40;
    end
    return 8'h80;
  endfunction
  assign early = leave(x);

  function automatic logic [7:0] by_name(input logic [7:0] v, input logic en);
    by_name = v;
    if (en) by_name[3:0] = ~by_name[7:4];
  endfunction
  assign named = by_name(x, a);

  function automatic logic [7:0] all_of(input logic [1:0] sel);
    unique case (sel)
      2'd0: return x;
      2'd1: return y;
      default: return x & y;
    endcase
  endfunction
  assign chosen = all_of(x[1:0]) + all_of(y[1:0]);

  function automatic int count(input logic [7:0] v);
    count = 0;
    foreach (v[i]) count += v[i];
  endfunction
  always_comb begin
    ones = 8'(count(x));
    if (count(y) > 4) ones = '1;
    looped = '0;
    for (int i = 0; i < 4; i++) looped ^= by_name(x + 8'(i), y[i]);
  end

  // It reads what the process has given the signal so far.
  function automatic logic [7:0] reads();
    return shared ^ 8'h0f;
  endfunction
  always_comb begin
    shared = x;
    seen = reads();
    shared = y;
    if (a) seen = seen + reads();
  end

  function automatic void split(
    input logic [7:0] v, output logic [3:0] upper, output logic [7:0] lower
  );
    upper = v[7:4];
    lower = {4'h0, v[3:0]};
  endfunction
  task automatic swap(inout logic [7:0] p, inout logic [7:0] q);
    logic [7:0] t;
    t = p;
    p = q;
    if (a) q = t;
  endtask
  task automatic step(input logic [7:0] by);
    if (by == 0) return;
    stepped = stepped + by;
  endtask
  always_comb begin
    high = '0;
    split(x, high[5:2], low);
    swapped_x = x;
    swapped_y = y;
    if (b) swap(swapped_x, swapped_y);
    stepped = 8'd1;
    step(x);
    step(8'd2);
    void'(count(x));
  end

  // Sized to its argument and to what it returns.
  function automatic logic signed [5:0] widen(input logic signed [5:0] v);
    return v - 1;
  endfunction
  assign extended = widen(s);

  always_ff @(posedge clk) begin
    if (a) registered <= pkg::mul2(registered) ^ x;
    if (b) registered[3:0] <= leave(y);
  end
  leaf u_leaf (.v(pkg::mul2(x)), .o(connected));
endmodule

module leaf (input logic [7:0] v, output logic [7:0] o);
  function automatic logic [7:0] invert(input logic [7:0] v);
    return ~v;
  endfunction
  for (genvar i = 0; i < 2; i++) begin : gen_half
    // Declared around the block that calls it.
    assign o[4*i+:4] = 4'(invert(v) >> (4 * i));
  end
endmodule
