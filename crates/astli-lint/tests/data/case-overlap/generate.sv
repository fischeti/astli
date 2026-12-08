// A `case` in a generate block is judged at the parameters it is built with,
// here its top's defaults, and one in a block nothing builds is not
// judged: at `W = 3`, where `g_wide` is not built, `C` and `D` would
// truncate onto `A` and `B`. In `g_narrow`, built, they do.
module generate_overlap #(
  parameter bit Wide = 1'b0,
  localparam int unsigned W = Wide ? 4 : 3
) (
  input  logic [W-1:0] sel_i,
  output logic [7:0]   data_o
);
  localparam logic [W-1:0] A = W'(5);
  localparam logic [W-1:0] B = W'(6);

  if (Wide) begin : g_wide
    localparam logic [W-1:0] C = W'(13);
    localparam logic [W-1:0] D = W'(14);
    always_comb begin
      unique case (sel_i)
        A: data_o = 8'd1;
        B: data_o = 8'd2;
        C: data_o = 8'd3;
        D: data_o = 8'd4;
        default: data_o = '0;
      endcase
    end
  end else begin : g_narrow
    localparam logic [W-1:0] C = W'(13);
    always_comb begin
      unique case (sel_i)
        A: data_o = 8'd1;
        C: data_o = 8'd3;
        default: data_o = '0;
      endcase
    end
  end
endmodule
