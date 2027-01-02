// What a `bind` adds is typed as an instance written in its target is, its
// overrides and connections given to the types of the definition's ports
// and parameters, but the names in them are those of the target's scope,
// not those around the `bind`: `.*` and `.name` find the target's, and a
// parameter in an override is its own, not the one of the same name in the
// file of the `bind`. One into a chosen instance is typed in that
// instance's body alone, and one a generate block or the target holds is
// no different.
module check #(parameter int W = 1) (
  input logic [W-1:0] data,
  input logic valid,
  input logic ok,
  output logic seen
);
endmodule

module target #(parameter int W = 4);
  logic [W-1:0] data;
  logic [1:0] narrow;
  logic valid;
  logic ok;
  logic seen;
endmodule

module top;
  target u_a ();
  target #(.W(6)) u_b ();
  target u_c ();
  // Not the target's `W`, `data` or `valid`.
  localparam int W = 99;
  logic [99:0] data;
  logic valid;
  bind target : u_c check #(.W(W)) u_chosen (.*);
  if (1) begin : gen_bound
    bind target check #(.W(2)) u_generate (.data(narrow), .valid, .ok, .seen);
  end
  own u_own ();
endmodule

module own;
  logic valid, ok, seen;
  bind own check u_self (.data(1'b1), .valid, .ok, .seen);
endmodule

bind target check #(.W(W)) u_all (.*);
bind target check #(W) u_named (.data(narrow), .valid, .ok(ok & valid), .seen());
bind target check #(.W(2)) u_position (narrow, valid, ok, seen);
bind target nowhere u_unknown (.data(narrow), .valid);
