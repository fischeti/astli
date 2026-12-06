// A shift a parameter sets is reported where the body built shifts every
// bit out, and not in a branch a constant condition rules out.
module sub #(parameter int W = 4, parameter int S = 2) (
  input  logic [W-1:0] a,
  output logic [W-1:0] y
);
  assign y = a << S;
  if (S < W) begin : g_fits
    assign y = a >> S;
  end
  assign y = S < W ? a >> S : '0;
endmodule

module top (
  input  logic [3:0] a,
  output logic [3:0] y, z
);
  sub #(.W(4), .S(2)) u_fits (.a, .y);
  sub #(.W(4), .S(4)) u_out (.a, .y(z));
endmodule
