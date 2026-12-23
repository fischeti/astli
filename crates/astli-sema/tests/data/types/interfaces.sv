// A type of an interface names its definition, the values of its parameters
// and the modport selected; what is read through it has the type the
// interface declares it with, at those parameters.
interface bus_if #(parameter int W = 4, parameter type T = logic [W-1:0]) (input logic clk);
  typedef logic [W:0] sum_t;
  localparam int Twice = 2 * W;
  T data;
  logic [Twice-1:0] wide;
  logic lanes [3];
  clocking cb @(posedge clk);
    input data;
    output renamed = wide;
  endclocking
  modport host (output data, output .low(wide[1:0]));
  modport timed (clocking cb);
  function automatic sum_t sum();
    return data + 1;
  endfunction
endinterface

module top (input logic clk);
  bus_if #(8) eight (clk);
  bus_if #(.T(real)) reals (clk);
  bus_if #(16) many [2] (clk);
  virtual bus_if four_v;
  virtual bus_if #(8) eight_v;
  virtual interface bus_if #(.W(8)).host host_v;
  virtual bus_if #(16) many_v [2];
  logic q;
  function automatic void reads();
    eight_v = eight;
    q = eight_v == null;
    q = eight_v.data[0];
    q = eight_v.wide[0] ^ four_v.wide[0];
    q = eight_v.sum();
    q = host_v.low;
    q = eight_v.lanes[0];
    q = eight_v.cb.data;
    q = eight_v.cb.renamed;
    q = many_v[1].wide[0];
    many_v[1] = many[1];
    q = reals.data > 1.0;
    q = eight.host.low;
    q = eight_v.Twice;
  endfunction
  ported u_ported (.bus(eight), .buses(many), .any(eight));
endmodule

// The interface a port names is taken at its defaults where no instance
// connects it; a type parameter's default there is no more than a
// placeholder. A generic port names none.
module ported (bus_if.host bus, bus_if buses [2], interface any);
  logic q;
  function automatic void reads();
    q = bus.data;
    q = bus.low;
    q = buses[0].wide;
    q = any.wide;
  endfunction
endmodule

// A class's own parameter has no value, and leaves the interface's open.
package drivers;
class driver #(parameter int W = 8);
  virtual bus_if #(.W(W)) bus;
  function new(virtual bus_if #(.W(W)) bus);
    this.bus = bus;
  endfunction
  logic q;
  function void run();
    q = bus.lanes[1];
    q = bus.data;
  endfunction
endclass
endpackage
