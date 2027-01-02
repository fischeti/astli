// A bound instance is held to its definition as any instance is, and its
// target must be declared, even one before `:` whose list names an
// instance. A name the target does not declare is an error in an override
// and in `.name`, but for a net the target declares by using it. In the
// value of a connection it is not: the connection may declare a net, and
// a name of the expression itself, as an iterator, is no target's.
module target;
  logic q;
  int arr[3];
  assign maybe_net = q;
endmodule

module chk #(parameter int P = 0) (input logic a);
endmodule

module drv (input int i, output int o);
endmodule

bind target chk u_chk (.a(q), .b(q));
bind target chk u_implicit (.a(maybe_net));
bind target chk #(.P(no_net)) u_absent (.a(q));
bind target chk u_short (.a);
bind target chk u_linked (.a(later));
bind target chk u_called (.a($signed(later)));
bind target chk u_iterator (.a(arr.sum() with (item + 1)));
bind target drv u_first (.i(arr[0]), .o(link));
bind target drv u_second (.i(link), .o());
bind nowhere chk u_lost (.a(q));

// Where the target allows no implicit net, the value of a connection is judged
// too.
`default_nettype none
module strict;
  logic q;
endmodule
`default_nettype wire
bind strict chk u_strict (.a(absent));

module top;
  target u_t ();
  bind elsewhere : u_t chk u_listed (.a(q));
endmodule
