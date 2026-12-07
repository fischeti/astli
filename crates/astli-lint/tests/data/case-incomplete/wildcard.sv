// A `casez` pattern matches every value its `z` and `?` bits leave free,
// and a `casex` pattern those its `x` bits do too; an `x` in a `casez`
// pattern is no wildcard.
module wildcard_cases (
  input  logic [3:0] s_i,
  output logic       y_o
);
  always_comb begin
    casez (s_i)
      4'b1???: y_o = 1'b1;
      4'b01??: y_o = 1'b0;
      4'b00?z: y_o = 1'b1;
    endcase
    casez (s_i)
      4'b1???: y_o = 1'b1;
      4'b0?1?: y_o = 1'b0;
    endcase
    casez (s_i)
      4'b1???: y_o = 1'b1;
      4'b0xxx: y_o = 1'b0;
    endcase
    casex (s_i)
      4'b1???: y_o = 1'b1;
      4'b0xxx: y_o = 1'b0;
    endcase
  end
endmodule
