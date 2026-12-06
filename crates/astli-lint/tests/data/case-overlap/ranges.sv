// A `case … inside` range matches each value between its bounds, so two
// ranges overlap where they share one. In a `unique` case that is a
// violation; in a plain one only a range the ones before it hold whole is
// reported.
module ranges (
  input  logic [3:0] s_i,
  output logic       y_o
);
  always_comb begin
    unique case (s_i) inside
      [0:7]:   y_o = 1'b1;
      [4:9]:   y_o = 1'b0;
      default: y_o = 1'b0;
    endcase
    case (s_i) inside
      [0:7]:   y_o = 1'b1;
      [4:9]:   y_o = 1'b0;
      default: y_o = 1'b0;
    endcase
    case (s_i) inside
      [0:3], [8:$]: y_o = 1'b1;
      [10:12]:      y_o = 1'b0;
      default:      y_o = 1'b0;
    endcase
  end
endmodule
