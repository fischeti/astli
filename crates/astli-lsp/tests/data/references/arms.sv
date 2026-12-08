// Arms of one construct may share a block name, and a name through it is
// a use of the member in each, whichever is built.
module arms #(
  parameter bit Big = 1'b0
) (
  input  logic [7:0] a_i,
  output logic [7:0] b_o
);
  if (Big) begin : g_impl
    function automatic logic [7:0] scale(logic [7:0] x);
//                                 ^
      return x << 1;
    endfunction
  end else begin : g_impl
    function automatic logic [7:0] scale(logic [7:0] x);
//                                 ^
      return x;
    endfunction
  end

  assign b_o = g_impl.scale(a_i);
endmodule
