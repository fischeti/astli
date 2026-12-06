// What may match any value is not reported: an item that is a signal, or
// a name sema cannot see. Nor is a `case` whose values are not counted: a
// selector wider than 16 bits, a constant one, which the parameters
// decide, as in `case (1'b1)` whose items are conditions, a `randcase`,
// and a class's method, whose class is not elaborated.
module unknown_cases #(
  parameter logic [1:0] Mode = 2'd0
) (
  input  logic [1:0]  s_i,
  input  logic [1:0]  t_i,
  input  logic [16:0] wide_i,
  input  logic        a_i,
  input  logic        b_i,
  output logic        y_o
);
  always_comb begin
    case (s_i)
      2'd0: y_o = 1'b0;
      t_i:  y_o = 1'b1;
    endcase
    case (s_i)
      2'd0:            y_o = 1'b0;
      missing_pkg::Of: y_o = 1'b1;
    endcase
    case (wide_i)
      17'd0: y_o = 1'b0;
    endcase
    unique case (1'b1)
      a_i: y_o = 1'b0;
      b_i: y_o = 1'b1;
    endcase
    case (Mode)
      2'd0: y_o = 1'b0;
    endcase
  end

  initial randcase
    1: y_o = 1'b0;
  endcase
endmodule

class picker;
  function bit pick(logic [1:0] s);
    case (s)
      2'd0: return 1'b0;
    endcase
    return 1'b1;
  endfunction
endclass
