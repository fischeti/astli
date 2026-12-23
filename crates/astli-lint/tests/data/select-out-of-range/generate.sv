// What an iteration of a generate loop reads is judged with its genvar's
// value, in each of them, whether or not its types take that value.
module top #(parameter int N = 4) (
  input  logic       clk,
  input  logic [1:0] addr,
  input  logic [3:0] v,
  output logic [7:0] y,
  output logic [7:0] z
);
  for (genvar i = 0; i < N; i++) begin : g_same
    always_ff @(posedge clk) if (addr == i) y[i] <= v[i + 1];
    assign z[2*i+:2] = v >> (i + 1);
  end
  for (genvar i = 0; i < N; i++) begin : g_width
    logic [i:0] w;
    assign w = v[i:0];
    assign y[4+i] = w[2] & (w >> 2);
  end
  for (genvar i = 0; i < N; i++) begin : g_nested
    localparam int J = i + 1;
    if (1) begin : g_inner
      logic a;
      logic [1:0] b;
      assign a = v[J];
      assign b = J;
      assign a = addr == J;
    end
  end
endmodule
