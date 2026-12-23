// A port of any interface has a port for each signal of the one it is given,
// each of which may go both ways.
interface bus (input logic clk);
  logic valid, ready;
  logic [7:0] data;
  logic seen;
endinterface

module any (interface it);
  assign it.valid = it.seen;
  assign it.data[7:4] = {it.data[2:0], it.ready};
endmodule

module top (input logic clk);
  bus one (.*);
  any u_any (.it(one));
endmodule
