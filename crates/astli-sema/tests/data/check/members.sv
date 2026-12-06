// A member a struct, a union or an interface lacks. A struct with a member
// sema cannot see, one a type parameter's struct default may stand for, an
// interface with a generate block it does not name, and a generic interface
// port are not judged.
interface bus_if;
  logic req;
  logic ack;
  modport m (output req, input ack, input .done(ack));
endinterface

module s (bus_if.m b);
  assign b.reqq = 1'b1;
  assign b.req = b.done;
endmodule

module t;
  typedef struct packed { logic [3:0] addr; logic vld; } req_t;
  typedef union packed { logic [7:0] a; logic [7:0] b; } u_t;
  typedef struct packed { req_t req; logic last; } beat_t;
  localparam req_t Reset = '0;
  req_t r;
  u_t v;
  beat_t q;
  bus_if bi ();
  virtual bus_if vif;
  logic x;
  initial begin
    x = r.addrr[0];
    x = v.c[0];
    x = bi.ackk;
    x = vif.reqq;
    x = q.req.addr[0] | q.req.vldd | q.lastt;
    x = Reset.vld | Reset.valid;
    x = r.addr[0] | v.a[0] | bi.ack | q.last;
  end
  s u (.b(bi));
endmodule

interface gen_if #(parameter bit Wide = 1);
  logic a;
  if (Wide) begin
    logic b;
  end
endinterface

module silent (interface g);
  typedef struct { unknown_pkg::t a; logic b; } opaque_t;
  opaque_t o;
  gen_if gi ();
  logic x;
  assign x = o.c | gi.genblk1.b | gi.c | g.anything;
endmodule

module typed #(parameter type T = t_pkg::cfg_t);
  T c;
  logic x;
  assign x = c.only_in_override;
endmodule

package t_pkg;
  typedef struct packed { logic en; } cfg_t;
endpackage

class holder #(type T = t_pkg::cfg_t);
  T c;
  t_pkg::cfg_t d;
  function void f();
    c.only_in_override = d.enn;
  endfunction
endclass

// In a generate block, which may not be built, a warning.
module maybe #(parameter bit En = 0);
  typedef struct packed { logic req; } ctrl_t;
  ctrl_t c;
  logic x;
  if (En) begin : gen_en
    assign x = c.wr_data;
  end
endmodule
