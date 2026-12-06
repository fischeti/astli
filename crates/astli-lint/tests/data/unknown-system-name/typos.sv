// A name that is no system task or function of the standard is reported,
// called, used as a task or an expression; one near a standard name says
// which it may be.
module typos;
  int a;
  initial begin
    $fdisply("hi");
    $dumpvras;
    a = $clog3(8);
    $display("%0d", $bitz(a));
    a = $vendor_task(a);
    $x();
  end
endmodule
