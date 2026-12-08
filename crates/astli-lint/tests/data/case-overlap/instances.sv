// A `case` is judged in each body the tops build: `u_narrow` builds
// `picked` at `W = 3`, where `13` truncates onto `5`, though at its defaults
// the items are distinct. `spare`, which no top builds, is not judged,
// though at its defaults its items overlap.
module picked #(
  parameter int unsigned W = 4
) (
  input  logic [W-1:0] sel_i,
  output logic [7:0]   data_o
);
  always_comb begin
    unique case (sel_i)
      W'(5):   data_o = 8'd1;
      W'(13):  data_o = 8'd2;
      default: data_o = '0;
    endcase
  end
endmodule

module spare #(
  parameter int unsigned W = 3
) (
  input  logic [W-1:0] sel_i,
  output logic [7:0]   data_o
);
  always_comb begin
    unique case (sel_i)
      W'(5):   data_o = 8'd1;
      W'(13):  data_o = 8'd2;
      default: data_o = '0;
    endcase
  end
endmodule

module instances_top (
  input  logic [3:0] sel_i,
  output logic [7:0] wide_o,
  output logic [7:0] narrow_o,
  output logic [7:0] spare_o
);
  picked u_wide (
    .sel_i,
    .data_o(wide_o)
  );
  picked #(.W(3)) u_narrow (
    .sel_i (sel_i[2:0]),
    .data_o(narrow_o)
  );
  if (1'b0) begin : g_never
    spare u_spare (
      .sel_i (sel_i[2:0]),
      .data_o(spare_o)
    );
  end else begin : g_none
    assign spare_o = '0;
  end
endmodule
