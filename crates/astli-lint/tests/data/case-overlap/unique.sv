// A `unique` or `unique0` case says no two items match one value; a
// `priority` case takes the first item that matches, as a plain one does.
// A member listed by two items is the same label written twice, which is
// `duplicate-case-item`'s.
module unique_cases (
  input  logic [1:0] s_i,
  output logic       y_o
);
  typedef enum logic [1:0] {Idle, Busy, Done} state_e;
  state_e st;

  always_comb begin
    unique case (s_i)
      2'd0, 2'd1: y_o = 1'b0;
      2'd2, 2'd3: y_o = 1'b1;
    endcase
    unique0 casez (s_i)
      2'b0?:      y_o = 1'b0;
      2'b?1:      y_o = 1'b1;
    endcase
    priority casez (s_i)
      2'b0?:      y_o = 1'b0;
      2'b?1:      y_o = 1'b1;
      default:    y_o = 1'b0;
    endcase
    unique case (st)
      Idle, Busy: y_o = 1'b0;
      Done, Busy: y_o = 1'b1;
    endcase
  end
endmodule
