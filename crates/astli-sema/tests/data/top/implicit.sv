// Nets names declare by their use, connected to ports, an interface
// instance's among them, assigned, selected and read, and in a generate
// block, leave a top's parameters to be set as any top's are.
//> set top N=2
//> literal top N=3
interface bus_if (input logic clk);
  logic valid;
endinterface

module sub (input logic [7:0] d_i, output logic q_o);
  assign q_o = d_i[0];
endmodule

module top #(parameter int N = 1) (input logic [7:0] data_i, output logic q_o);
  sub u_conn (.d_i(data_i), .q_o(linked));
  sub u_again (.d_i(data_i), .q_o(linked));
  localparam int W = $bits(linked);
  bus_if bus (.clk(clock));
  assign clock = data_i[1] ^ linked;
  assign bus.valid = linked & clock;
  assign {carry, sum[0]} = data_i[1:0];
  sub u_sel (.d_i({6'b0, carry, sum}), .q_o(q_o));
  for (genvar i = 0; i < 2; i++) begin : g_lane
    sub u_lane (.d_i(data_i), .q_o(lane));
    assign lane_q = lane;
  end
endmodule
