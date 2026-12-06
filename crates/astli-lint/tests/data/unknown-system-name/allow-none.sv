// option: allow
// An empty list reports every name the standard does not have.
module allow_none;
  initial begin
    $fsdbDumpvars(0, allow_none);
    $vcdpluson;
    $display("x");
  end
endmodule
