// What a `bind` adds is an instance like any other, its connections the
// values of expressions written as the target sees them: a name in them is
// the target's, never one of the same name around the `bind`. Every
// instance of the target gets it, each with its own parameters. An output
// drives a net of the target.
// An interface a `bind` adds is flattened into the target, its ports
// connected as the target's names.
interface tap_if (input logic [3:0] data, input logic valid);
  logic seen;
  assign seen = valid & data[0];
endinterface

module monitor #(parameter int W = 1) (
  input logic [W-1:0] data,
  input logic valid,
  output logic [W-1:0] seen
);
  assign seen = valid ? data : '0;
endmodule

module stage #(parameter int W = 4) (
  input logic [W-1:0] d,
  input logic v,
  output logic [W-1:0] q
);
  logic [W-1:0] held, tap, more;
  logic ok;
  assign held = d;
  assign ok = v;
  assign q = held;
endmodule

module top (
  input logic [3:0] d,
  input logic v,
  output logic [3:0] q,
  output logic [5:0] q6
);
  // Not what the bound instances are connected to.
  logic [3:0] held;
  logic ok;
  stage #(.W(4)) u_a (.d, .v, .q);
  stage #(.W(6)) u_b (.d({2'b00, d}), .v, .q(q6));
  if (1) begin : gen_bound
    bind stage monitor #(W) u_generate (held, ok, more);
  end
endmodule

bind stage monitor #(.W(W)) u_all (.data(held), .valid(ok & v), .seen(tap));
bind stage tap_if u_tap (.data(held), .valid(ok));
