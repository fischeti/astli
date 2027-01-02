`timescale 1ns/1ns
// Each round of a loop has an `automatic` variable of its own, as long as a
// process reads it.
module top;
  initial begin
    for (int i = 0; i < 3; i++) begin
      automatic int mine = i + 1;
      fork
        #(mine) $display("%0t %0d of %0d", $time, mine, i);
      join_none
    end
    wait fork;
    $display("done");
  end
endmodule
