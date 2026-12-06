// A label that is a parameter matches the value the definition's defaults
// give it, a parameter of a package too.
package widths_pkg;
  localparam logic [1:0] Last = 2'd3;
endpackage

module parameter_cases #(
  parameter logic [1:0] First = 2'd0
) (
  input  logic [1:0] s_i,
  output logic       y_o
);
  localparam logic [1:0] Second = First + 2'd1;

  always_comb begin
    case (s_i)
      First, Second, 2'd2: y_o = 1'b0;
      widths_pkg::Last:    y_o = 1'b1;
    endcase
    case (s_i)
      First, Second, widths_pkg::Last: y_o = 1'b0;
    endcase
  end
endmodule
