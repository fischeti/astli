// Few inputs are all tried, which proves that two forms are the same. With
// more, that none was found that tells them apart is all there is to say.
// A bit that is not defined is no difference, but is no proof either.
module top (
  input  logic [ 3:0] few_i,
  input  logic [31:0] many_i,
  output logic        few_o,
  output logic [31:0] many_o,
  output logic        rare_o,
  output logic [ 3:0] defined_o
);
  assign few_o = ~(few_i[0] & few_i[1]);
  assign many_o = many_i + many_i;
  assign rare_o = many_i == 32'd123456;
  always_comb
    case (few_i)
      4'd0: defined_o = 4'd1;
      4'd1: defined_o = 4'd2;
      default: defined_o = 'x;
    endcase
endmodule
// The new version.
module top (
  input  logic [ 3:0] few_i,
  input  logic [31:0] many_i,
  output logic        few_o,
  output logic [31:0] many_o,
  output logic        rare_o,
  output logic [ 3:0] defined_o
);
  assign few_o = ~few_i[0] | ~few_i[1];
  assign many_o = {many_i[30:0], 1'b0};
  assign rare_o = 1'b0;
  assign defined_o = few_i == 4'd0 ? 4'd1 : few_i == 4'd1 ? 4'd2 : 4'd0;
endmodule
