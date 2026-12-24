// An interface without a modport may be driven from either side: its clock
// begins where the one side that drives it does, or at the signal itself
// where none does, as a testbench's.
interface wires;
  logic clk, idle;
endinterface
module drive (input logic clk_i, wires bus);
  assign bus.clk = clk_i;
endmodule
module forward (wires bus, input logic d_i, output logic [1:0] q_o);
  leaf u_clk (.clk_i(bus.clk), .d_i, .q_o(q_o[0]));
  leaf u_idle (.clk_i(bus.idle), .d_i, .q_o(q_o[1]));
endmodule
module leaf (input logic clk_i, d_i, output logic q_o);
  always_ff @(posedge clk_i) q_o <= d_i;
endmodule
module top (input logic clk_i, d_i, inout wire pad_io, output logic [2:0] q_o);
  wires bus ();
  forward u_forward (.bus, .d_i, .q_o(q_o[1:0]));
  drive u_drive (.clk_i, .bus);
  leaf u_pad (.clk_i(pad_io), .d_i, .q_o(q_o[2]));
endmodule
