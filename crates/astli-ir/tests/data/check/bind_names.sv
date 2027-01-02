// What a `bind` connects is lowered in its target's scope. A name the target
// does not declare is not lowered, and a synthesized top says so; sema
// reports it only in an override, as a connection may declare a net.
module leaf (input logic a, output logic q);
  assign q = a;
  assign seen = a;
endmodule

module probe (input logic x);
endmodule

bind leaf probe u_absent (.x(no_net));
bind leaf probe u_implicit (.x(seen));
bind leaf probe u_port (.x(q));

module top (input logic a, output logic q);
  leaf u_leaf (.a, .q);
endmodule
