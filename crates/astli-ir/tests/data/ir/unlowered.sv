// What stays opaque beside processes: a call, a value left floating, a
// target that is not known before it runs. What reads part of a signal and
// part past its end has the part there is. That is here, as are a `$` in a
// set, narrow elements in one and a struct that is not packed: Verilator
// reads them wrong or not at all, and simulates no module that is not
// lowered whole.
module top (
  input logic [7:0] a,
  input logic [2:0] n,
  input logic signed [3:0] i,
  input logic [5:0] g[2],
  output logic [7:0] called, given,
  output wire floating,
  output logic [7:0] target,
  output logic [3:0] past_end, below_start, across,
  output logic anywhere, open,
  output logic [4:0] through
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
endmodule

module leaf (input logic [7:0] a, output logic [7:0] y);
  assign y = a;
endmodule
