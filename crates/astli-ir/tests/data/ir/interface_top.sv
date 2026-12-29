// Nothing connects the interface ports of a top, so each has the signals of
// its interface with its parameters at their defaults, a type among them,
// also in the modules the top passes it to. What the interface drives itself
// is not the top's.
interface bus #(parameter int W = 4, parameter type T = logic [1:0]) (input logic clk);
  logic valid, ready;
  logic [W-1:0] data;
  T extra;
  logic seen;
  modport src (output valid, data, extra, input ready);
  modport dst (input valid, data, extra, seen, output ready);
  always_ff @(posedge clk) seen <= valid & ready;
endinterface

module source (bus.src out);
  assign out.valid = out.ready;
  assign out.data = {4{out.ready}};
  assign out.extra = 2'b10;
endmodule

module top (bus.dst in[2], bus.src out, bus.src down);
  source u_source (.out(down));
  assign out.valid = in[0].valid & in[1].valid;
  assign out.data = in[0].data;
  assign out.extra = in[1].extra;
  for (genvar i = 0; i < 2; i++) begin : gen_in
    assign in[i].ready = out.ready;
  end
endmodule
