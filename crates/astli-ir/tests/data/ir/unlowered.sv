// What stays opaque beside processes: a value left floating, and a target
// that is not known before it runs. What reads or writes part of a signal
// and part past its end has the part there is. That is here, as are a `$` in
// a set, narrow elements in one, a struct that is not packed, a `bit` that is
// not written and a reset that says nothing of some selectors: some Verilator
// takes each wrong or not at all, and simulates no module that is not lowered
// whole.
module top (
  input logic [7:0] a,
  input logic [2:0] n,
  input logic signed [3:0] i,
  input logic [5:0] g[2],
  output logic [7:0] called, given, sliced, shifted, unset,
  output wire floating,
  output logic [7:0] target,
  output logic [3:0] past_end, below_start, across,
  output logic anywhere, open,
  output logic [4:0] through,
  input logic clk, rst_n,
  output logic [7:0] either
);
  typedef struct {
    logic [2:0] id;
    logic [4:0] data[2];
  } open_t;
  open_t o, from_pattern;
  function automatic logic [7:0] invert(input logic [7:0] x);
    return ~x;
  endfunction
  assign called = invert(a);
  assign floating = a[0] ? a[1] : 1'bz;
  assign target[n] = a[0];
  assign past_end = a[6+:4];
  assign below_start = a[-2+:4];
  assign across = a[i+:4];
  assign anywhere = a inside {g};
  assign open = i inside {[$:-2]};
  assign from_pattern = '{id: a[2:0], data: '{a[4:0], a[7:3]}};
  assign o.id = from_pattern.id, o.data = from_pattern.data;
  assign through = o.data[1] ^ o.data[n[0]] ^ 5'(o.id);
  leaf u_leaf (.a(invert(a)), .y(given));
  always_comb begin
    sliced = a;
    sliced[i+:4] = {4{n[0]}};
    shifted = a;
    for (int i = -1; i < 9; i += 2) shifted[i+:2] = n[1:0];
  end
  // An automatic variable of two states starts as 0 in each call.
  function automatic bit [7:0] sparse(input logic en);
    bit [7:0] t;
    if (en) t[3:0] = a[3:0];
    return t;
  endfunction
  assign unset = sparse(n[0]);
  // It resets to the constant that every arm gives.
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n)
      unique case (n)
        3'd0: either <= 8'h77;
        3'd2: either <= 8'h77;
      endcase
    else either <= a;
endmodule

module leaf (input logic [7:0] a, output logic [7:0] y);
  assign y = a;
endmodule
