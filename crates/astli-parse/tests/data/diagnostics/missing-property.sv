// An assertion takes a property. One that has only a clock and a reset, as a
// macro that expands to nothing leaves it, is an error where the property
// belongs, and the reset is not taken for it.
module m;
  assert property (@(posedge clk) disable iff (!rst_n) );
  assert property (@(posedge clk) disable iff (!rst_n) a);
  property p;
    @(posedge clk) disable iff (!rst_n) a;
  endproperty
endmodule
