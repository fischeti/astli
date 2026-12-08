// The arms of a generate `case` may share a block name, and a hierarchical
// name through it reads whichever arm is built: each arm's `s`. A read
// inside an arm reads that arm's own, so `t` in the last arm is never
// read.
module arms #(
  parameter int Mode = 0
) (
  input  logic [7:0] a_i,
  output logic [7:0] b_o,
  output logic [7:0] c_o
);
  case (Mode)
    0: begin : g_impl
      logic [7:0] s, t;
      assign s = a_i;
      assign t = a_i;
      assign c_o = t;
    end
    default: begin : g_impl
      logic [7:0] s, t;
      assign s = a_i << 1;
      assign t = a_i;
      assign c_o = a_i;
    end
  endcase

  assign b_o = g_impl.s;
endmodule
