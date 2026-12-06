// A port that names no modport takes the one its connection selects,
// `.b(bi.dev)`, or the one the port connected to it names, and reaches
// only what that lists. Connected to the interface itself, everything.
interface bus_if;
  logic req, ack, other;
  modport host (output req, input ack);
  modport dev (input req, output ack);
endinterface

module dev (bus_if b);
  assign b.ack = b.req;
  assign b.req = b.other;
endmodule

module whole (bus_if b);
  assign b.req = b.other;
endmodule

module inner (bus_if b);
  assign b.ack = 1'b0;
endmodule

module outer #(parameter bit Never = 0) (bus_if.host b);
  inner u_inner (.b);
  if (Never) begin : g_never
    dev u_dev (.b(b));
  end
endmodule

module top;
  bus_if bi (), bj (), bk ();
  dev u_dev (.b(bi.dev));
  whole u_whole (.b(bj));
  outer u_outer (.b(bk));
endmodule
