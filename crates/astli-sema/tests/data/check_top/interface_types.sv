// What is read through an interface port has the type the connected
// instance's parameters give it, and a type parameter's the type given:
// here one body's checks fail and the other's hold.
typedef enum logic [1:0] {Idle, Busy, Done} state_e;

interface bus_if #(parameter int W = 8, parameter type T = logic);
  T data;
  logic [W-1:0] addr;
  modport dev (input data, input addr);
endinterface

module reader #(parameter type T = logic) (bus_if.dev bus);
  T copy;
  assign copy = bus.data;
endmodule

module wide (bus_if bus);
  virtual bus_if #(16) v;
  initial v = bus;
endmodule

// Its port is given what an outer one is connected to.
module pass (bus_if bus);
  wide u_wide (.bus);
endmodule

module generic (interface bus);
  state_e copy;
  assign copy = bus.data;
endmodule

// What an interface's own port is connected to is the instance's, and not
// part of a virtual interface's type, so it is not known through one.
interface pair_if (bus_if bus);
endinterface

module nested (pair_if pair);
  state_e copy;
  virtual pair_if v;
  assign copy = pair.bus.data;
  initial begin
    v = pair;
    v.bus.data = Idle;
  end
endmodule

module exposes (bus_if bus);
endmodule

module top;
  bus_if #(.T(state_e)) states ();
  bus_if #(.T(logic [1:0])) bits ();
  bus_if #(16) sixteen ();
  bus_if #(8) eights [2] ();
  bus_if unused ();
  reader #(.T(state_e)) u_same (.bus(states));
  reader #(.T(state_e)) u_differs (.bus(bits));
  pass u_sixteen (.bus(sixteen));
  pass u_eight (.bus(eights[1]));
  generic u_states (.bus(states));

  pair_if pair (.bus(bits));
  nested u_nested (.pair(pair));

  // An interface found through another instance's port.
  exposes u_exposes (.bus(bits));
  generic u_through (.bus(u_exposes.bus));

  // Only the instance decides a port that is left open, whatever its
  // interface's defaults.
  wide u_open ();
endmodule
