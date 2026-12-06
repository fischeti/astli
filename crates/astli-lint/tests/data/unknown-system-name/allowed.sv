// By default the waveform dumpers' names and the transaction recording UVM
// calls are not reported.
module allowed;
  initial begin
    $fsdbDumpfile("x.fsdb");
    $fsdbDumpvars(0, allowed);
    $vcdpluson;
    $vcdplusfile("x.vpd");
    $wlfdumpvars(0, allowed);
    $shm_open("x.shm");
    $begin_transaction(1, 2);
    $add_attribute(1, 2, "x");
  end
endmodule
