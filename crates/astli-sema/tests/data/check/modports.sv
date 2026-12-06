// A port of a modport reaches only what the modport lists, as it lists it:
// a signal or a subroutine it does not list is not reached, and an input
// is not written, nor a member of one that holds only bits. An output is
// read, a parameter and a type are reached all the same, and a modport
// expression and a clocking block are reached by the name listed. A port
// that names no modport, a generic one and a virtual interface without one
// reach everything. In a generate block that may not be built, a warning.
interface bus_if (input logic clk);
  typedef struct packed { logic a, b; } pair_t;
  parameter int W = 8;
  logic req, ack, other;
  logic [W-1:0] data;
  pair_t pair;
  function automatic logic busy(); return req & ~ack; endfunction
  function automatic logic idle(); return ~req; endfunction
  task automatic clear(); req = 1'b0; endtask
  clocking cb @(posedge clk);
    input ack;
    output req;
  endclocking
  modport m (output req, input ack, pair, .low(data[3:0]), clocking cb,
             import busy, import task clear());
  modport n (input req, output ack);
endinterface

module host #(parameter bit Extra = 0) (bus_if.m b);
  localparam int Width = b.W;
  logic [1:0] seen;
  logic [3:0] low;
  logic clk, idle;
  assign b.ack = 1'b1;
  assign b.req = b.other;
  assign clk = b.clk;
  assign low = b.low;
  assign b.low = 4'h0;
  assign seen = b.pair;
  assign b.pair.a = b.req;
  assign idle = b.idle();
  initial begin
    b.clear();
    if (b.busy()) b.cb.req <= 1'b1;
    if (b.cb.ack) b.clear();
  end
  if (Extra) begin : g_extra
    logic other;
    assign other = b.other;
  end
endmodule

module hosts (bus_if.n b [2]);
  assign b[0].ack = b[0].req;
  assign b[1].req = b[1].other;
endmodule

module open (bus_if b, interface g, interface.m gm);
  assign b.ack = b.other;
  assign g.ack = g.other;
  assign gm.ack = gm.other;
endmodule

class driver;
  virtual bus_if.n restricted;
  virtual bus_if whole;
  task automatic drive(virtual bus_if.n v);
    v.ack = v.req;
    v.req = v.other;
    whole.req = whole.other;
    restricted.ack = restricted.other;
  endtask
endclass
