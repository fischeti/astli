`timescale 1ns/1ns
// What runs beside what, and who waits for it.
module top;
  task automatic after(input int delay, input string name);
    #(delay) $display("%0t %s", $time, name);
  endtask

  initial begin
    fork
      after(3, "slow");
      after(1, "fast");
    join
    $display("%0t join", $time);
    fork
      after(3, "slow");
      after(1, "fast");
    join_any
    $display("%0t join_any", $time);
    wait fork;
    $display("%0t wait fork", $time);

    for (int i = 3; i > 0; i--) begin
      fork
        #2 $display("%0t beside", $time);
      join_none
      #1;
    end
    $display("%0t join_none", $time);
    wait fork;

    fork
      begin
        fork
          after(5, "never");
        join_none
        after(2, "first");
      end
      after(9, "never");
    join_any
    disable fork;
    #20 $display("%0t disabled", $time);
    fork
    join
    $display("%0t nothing to join", $time);
  end
endmodule
