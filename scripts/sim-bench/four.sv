// Four of a bench beside each other, each with its own memory, that run the
// same program.
module four (
  input  logic clk_i,
               rst_ni,
  input  logic load_en_i,
  input  logic [31:0] load_addr_i,
  input  logic [63:0] load_data_i,
  output logic        done_o,
  output logic [31:0] sum_o
);
  logic [3:0]       done;
  logic [3:0][31:0] sum;
  for (genvar i = 0; i < 4; i++) begin : gen_bench
    bench i_bench (
      .clk_i,
      .rst_ni,
      .load_en_i,
      .load_addr_i,
      .load_data_i,
      .done_o(done[i]),
      .sum_o (sum[i])
    );
  end
  assign done_o = &done;
  assign sum_o  = sum[0] + sum[1] + sum[2] + sum[3];
endmodule
