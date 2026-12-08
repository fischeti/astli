// A genvar and a generate block's parameters are constants, as a
// definition's are. A constant selected by a signal is not.
module generate_flops #(
  parameter int unsigned N = 2,
  parameter int unsigned DEPTHS [N] = '{4, 8},
  parameter logic [3:0] TABLE [4] = '{1, 2, 3, 4}
) (
  input  logic              clk_i,
  input  logic              rst_ni,
  input  logic [N-1:0]      en_i,
  input  logic [1:0]        sel_i,
  input  logic [N-1:0][3:0] d_i,
  output logic [N-1:0][3:0] q_o,
  output logic [N-1:0][3:0] r_o,
  output logic [N-1:0][3:0] s_o,
  output logic [N-1:0][3:0] t_o
);
  for (genvar i = 0; i < N; i++) begin : g_flop
    localparam int unsigned Depth = DEPTHS[i];
    always_ff @(posedge clk_i) begin
      if (!rst_ni) begin
        q_o[i] <= 4'(Depth);
        r_o[i] <= 4'(i);
        s_o[i] <= 4'(DEPTHS[i]);
      end else if (en_i[i]) begin
        q_o[i] <= d_i[i];
        r_o[i] <= d_i[i];
        s_o[i] <= d_i[i];
      end
    end
    always_ff @(posedge clk_i) begin
      if (!rst_ni) begin
        t_o[i] <= TABLE[sel_i];
      end else if (en_i[i]) begin
        t_o[i] <= d_i[i];
      end
    end
  end
endmodule

// A block the defaults do not build is judged all the same, and what is a
// constant there does not depend on them.
module generate_unbuilt #(
  parameter bit Enable = 1'b0
) (
  input  logic       clk_i,
  input  logic       rst_ni,
  input  logic [3:0] d_i,
  output logic [3:0] q_o,
  output logic [3:0] r_o
);
  if (Enable) begin : g_flop
    localparam int unsigned Init = 5;
    always_ff @(posedge clk_i) q_o <= d_i + 1;
    always_ff @(posedge clk_i) begin
      if (!rst_ni) begin
        r_o <= 4'(Init + $bits(d_i));
      end else begin
        r_o <= d_i;
      end
    end
  end
endmodule
