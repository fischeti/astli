// `1` and `'d1` are one value spelled two ways, and so are a parameter
// and the number it holds. The same label written twice is
// `duplicate-case-item`'s, not this rule's. An item that may match any
// value, as a signal or a name sema cannot see, is never found to be
// matched, nor to match an item after it.
module spelled #(
  parameter logic [1:0] One = 2'd1
) (
  input  logic [1:0] s_i,
  input  logic [1:0] t_i,
  output logic       y_o
);
  always_comb begin
    case (s_i)
      1:       y_o = 1'b1;
      'd1:     y_o = 1'b0;
      default: y_o = 1'b0;
    endcase
    case (s_i)
      One:     y_o = 1'b1;
      2'b01:   y_o = 1'b0;
      default: y_o = 1'b0;
    endcase
    case (s_i)
      2'd2:    y_o = 1'b1;
      2'd2:    y_o = 1'b0;
      default: y_o = 1'b0;
    endcase
    unique case (s_i)
      t_i:             y_o = 1'b1;
      missing_pkg::Of: y_o = 1'b1;
      2'd3:            y_o = 1'b0;
      default:         y_o = 1'b0;
    endcase
  end
endmodule
