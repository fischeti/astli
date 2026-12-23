// A width that takes a genvar's value is each iteration's own: the first of
// each loop fits, and the next is cut.
module top (input logic [7:0] v, output logic [1:0] y[4], output logic [1:0] z[4]);
  for (genvar i = 1; i < 3; i++) begin : g_width
    logic [i:0] w;
    assign w = v[i:0];
    assign y[i] = w;
  end
  for (genvar i = 1; i < 3; i++) begin : g_through
    localparam int W = i + 1;
    if (1) begin : g_inner
      assign z[i] = v[0+:W];
    end
  end
endmodule
