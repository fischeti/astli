// An integral selector of at most 16 bits is covered by an item for each
// of its two-state values, however each is spelled, and compared at the
// widest of the selector and its labels: `-1` matches a signed selector's
// `2'b11`, but no unsigned one's. An item with an `x` matches no such
// value.
module integral_cases (
  input  logic              [1:0] s_i,
  input  logic signed       [1:0] d_i,
  input  logic              [2:0] w_i,
  input  logic              [3:0] n_i,
  output logic              [1:0] y_o
);
  always_comb begin
    case (s_i)
      2'b00: y_o = 2'd1;
      2'b01: y_o = 2'd2;
      2'b10: y_o = 2'd3;
    endcase
    case (s_i)
      2'b00: y_o = 2'd1;
      1:     y_o = 2'd2;
      'd2:   y_o = 2'd3;
      2'h3:  y_o = 2'd0;
    endcase
    case (d_i)
      -2, -1, 0, 1: y_o = 2'd0;
    endcase
    case (s_i)
      0, 1, 2, -1: y_o = 2'd0;
    endcase
    priority case (w_i)
      3'd0, 3'd1, 3'd2, 3'd3, 3'd4, 3'd5, 3'd6: y_o = 2'd0;
      3'b11x: y_o = 2'd1;
    endcase
    case (n_i) inside
      [0:7]:    y_o = 2'd0;
      [8:$]:    y_o = 2'd1;
    endcase
    case (n_i) inside
      [0:7], 9: y_o = 2'd0;
      4'b11??:  y_o = 2'd1;
    endcase
  end
endmodule
