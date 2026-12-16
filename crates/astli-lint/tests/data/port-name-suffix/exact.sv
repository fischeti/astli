// An entry without a `*` names one port exactly, as a clock or reset a
// team leaves without a suffix.
// option: input clk *_i
module exact (
  input  logic clk,
  input  logic clk_i,
  input  logic rst,
  input  logic clk2,
  output logic q_o
);
endmodule
