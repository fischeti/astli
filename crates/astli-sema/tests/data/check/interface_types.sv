// A virtual interface takes an instance or another virtual interface of its
// own interface built with the same parameters, or `null`. One with a
// modport selected goes only where that modport, and not all of the
// interface, is wanted. A port takes an instance, whatever its parameters.
interface bus_if #(parameter int W = 8, parameter type T = logic);
  logic [W-1:0] data;
  T extra;
  modport host (output data);
  modport dev (input data);
endinterface

interface other_if;
  logic [7:0] data;
endinterface

interface pair_if (bus_if bus);
  logic valid;
endinterface

module takes (bus_if bus);
endmodule

module takes_host (input logic clk, bus_if.host bus);
endmodule

module takes_two (bus_if buses [2]);
endmodule

module takes_any (interface bus);
endmodule

module t (input logic clk, bus_if port, bus_if.dev dev);
  bus_if #(8) eight ();
  bus_if #(16) sixteen ();
  bus_if #(.T(int)) ints ();
  bus_if #(8) eights [2] ();
  other_if other ();
  virtual bus_if v, w;
  virtual bus_if #(.W(4 + 4)) same;
  virtual bus_if #(16) wide;
  virtual bus_if #(.T(int)) of_ints;
  virtual bus_if.host host;
  virtual bus_if.dev vdev;
  virtual other_if others;
  virtual bus_if list [$];
  logic b, loose;
  int n;

  initial begin
    v = eight;
    v = same;
    v = null;
    v = eights[0];
    v = b ? w : null;
    host = eight;
    host = eight.host;
    host = v;
    wide = sixteen;
    of_ints = ints;
    // The port's parameters are those of what connects it.
    v = port;
    wide = port;
    host = port.host;
    list.push_back(v);
    b = v == null;
    b = v != same;
    if (!v) b = 0;

    v = sixteen;
    v = wide;
    v = ints;
    v = other;
    v = others;
    v = host;
    host = eight.dev;
    host = dev;
    v = 1;
    n = v;
    b = v == wide;
    b = v + 1;
    n = -v;
  end

  takes u_ok (eight);
  takes u_wide (.bus(sixteen));
  takes u_port (.bus(port));
  takes u_sel (.bus(eight.host));
  takes_host u_host (.clk, .bus(eight));
  takes_host u_same (.clk, .bus(eight.host));
  takes_two u_two (.buses(eights));
  takes_any u_any (.bus(other));
  takes u_other (.bus(other));
  takes u_logic (.bus(loose));
  takes_host u_dev (.clk, .bus(dev));
  takes u_virtual (.bus(vdev));
  endmodule

// An interface that a class's own parameter sizes may have any width.
package drivers;
class driver #(parameter int W = 4);
  virtual bus_if #(W) bus;
  virtual bus_if #(16) wide;
  function void set(virtual bus_if #(W) of, virtual other_if other);
    bus = of;
    bus = wide;
    bus = other;
  endfunction
endclass
endpackage

// A connection by name alone is checked as one written in full.
module named (input logic clk, other_if bus);
  takes u_named (.bus);
  takes u_all (.*);
endmodule

// A generic port has the type of what connects it, which no top gives here.
module generic (interface bus, output logic q);
  assign q = bus.data;
endmodule
