// Each immediate assertion is reported, simple or deferred, at its keyword.
module immediate (
  input logic clk_i,
  input logic a_i
);
  always_comb begin
    assert (a_i);
    assume (a_i) else $error("a");
    cover (a_i);
    assert #0 (a_i);
    assume final (a_i);
    cover #0 (a_i) $display("covered");
  end
endmodule
