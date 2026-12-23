// An interface port is a port for each signal its modport lists, or for
// each signal where it names none, and an interface instance is part of
// the module: its signals and what it holds are the module's, and what
// connects its ports are nodes. An array of them is one of each by index.
interface bus (input logic clk);
  logic valid, ready;
  logic [7:0] data;
  logic seen;
  modport src (output valid, data, input ready);
  modport dst (input valid, data, output ready);
  always_ff @(posedge clk) seen <= valid & ready;
endinterface

interface wrap;
  bus inner (.clk(1'b0));
endinterface

module source (bus.src out);
  assign out.valid = 1'b1;
  assign out.data[3:0] = {4{out.ready}};
endmodule

module sink (bus.dst in[2]);
  for (genvar i = 0; i < 2; i++) begin : gen_in
    assign in[i].ready = in[i].valid;
  end
endmodule

module any (interface it);
  assign it.valid = it.seen;
  assign it.data[7:4] = {it.data[2:0], it.ready};
endmodule

module top (input logic clk);
  bus b[2] (.clk(clk));
  bus one (.*);
  wrap w ();
  source u_first (.out(b[0]));
  source u_second (.out(b[1].src));
  sink u_sink (.in(b));
  bus more[4] (.clk);
  sink u_slice (.in(more[1+:2]));
  any u_any (.it(one));
  source u_inner (.out(w.inner));
  logic seen;
  assign seen = b[1].seen & w.inner.ready;
endmodule
