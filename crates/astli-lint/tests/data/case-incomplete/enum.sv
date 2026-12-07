// A `case` over an enum covers it with an item for each member, whatever
// the base type's other values; `unique` and `unique0` say no other member
// occurs, but one still leaves the item a member needs unwritten. A
// `default` covers the rest.
module enum_cases (
  input  logic clk_i,
  output logic z_o
);
  typedef enum logic [1:0] {A, B, C} abc_e;
  abc_e st;

  always_comb begin
    case (st)
      A: z_o = 1'b0;
      B: z_o = 1'b1;
      C: z_o = 1'b0;
    endcase
    case (st)
      A, B: z_o = 1'b0;
    endcase
    unique case (st)
      A: z_o = 1'b0;
      B: z_o = 1'b1;
    endcase
    unique0 case (st)
      B: z_o = 1'b1;
      A, C: z_o = 1'b0;
    endcase
    unique case (st)
      A: z_o = 1'b0;
      default: z_o = 1'b1;
    endcase
  end
endmodule
