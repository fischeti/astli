// A `casez` or `casex` item whose every value a pattern before it matches
// is never taken. A priority encoder, each item overlapping the ones before
// it in part, is what a plain `casez` is for; in a `unique casez` the
// same items overlap.
module wildcards (
  input  logic [3:0] s_i,
  output logic [1:0] y_o
);
  always_comb begin
    casez (s_i)
      4'b1???: y_o = 2'd1;
      4'b11??: y_o = 2'd0;
      default: y_o = 2'd0;
    endcase
    casex (s_i)
      4'b0x1x: y_o = 2'd1;
      4'b0x0x: y_o = 2'd2;
      4'b001x: y_o = 2'd3;
      default: y_o = 2'd0;
    endcase
    casez (s_i)
      4'b???1: y_o = 2'd0;
      4'b??1?: y_o = 2'd1;
      4'b?1??: y_o = 2'd2;
      4'b1???: y_o = 2'd3;
      default: y_o = 2'd0;
    endcase
    unique casez (s_i)
      4'b???1: y_o = 2'd0;
      4'b??1?: y_o = 2'd1;
      default: y_o = 2'd0;
    endcase
  end
endmodule
