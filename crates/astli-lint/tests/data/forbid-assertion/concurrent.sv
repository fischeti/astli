// Each concurrent assertion is reported, as an item and as a statement; the
// property and sequence they name are declarations, and are not.
module concurrent (
  input logic clk_i,
  input logic a_i,
  input logic b_i
);
  property p_ab;
    @(posedge clk_i) a_i |=> b_i;
  endproperty

  sequence s_ab;
    a_i ##1 b_i;
  endsequence

  assert property (p_ab);
  a_holds: assume property (@(posedge clk_i) a_i);
  cover property (@(posedge clk_i) a_i);
  cover sequence (@(posedge clk_i) s_ab);
  restrict property (@(posedge clk_i) a_i);

  initial begin
    expect (@(posedge clk_i) a_i ##1 b_i) else $error("b");
  end

  always @(posedge clk_i) begin
    assert property (a_i |-> b_i);
  end
endmodule
