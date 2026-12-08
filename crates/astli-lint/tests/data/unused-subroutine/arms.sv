// The arms of a generate `if` may share a block name, and a hierarchical
// name through it calls whichever arm is built: each arm's `scale`. A
// call inside an arm calls that arm's own, so `round` in the `else` arm is
// never called.
module arms #(
  parameter bit Big = 1'b0
) (
  input  logic [7:0] a_i,
  output logic [7:0] b_o,
  output logic [7:0] c_o
);
  if (Big) begin : g_impl
    function automatic logic [7:0] scale(logic [7:0] x);
      return x << 1;
    endfunction
    function automatic logic [7:0] round(logic [7:0] x);
      return x & 8'hfe;
    endfunction
    assign c_o = round(a_i);
  end else begin : g_impl
    function automatic logic [7:0] scale(logic [7:0] x);
      return x;
    endfunction
    function automatic logic [7:0] round(logic [7:0] x);
      return x;
    endfunction
    assign c_o = a_i;
  end

  assign b_o = g_impl.scale(a_i);
endmodule
