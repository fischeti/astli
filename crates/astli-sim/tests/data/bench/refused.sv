// What a testbench can't be run with.
module top;
  class item;
    int value;
  endclass
  item it;
  int counts[string];
  initial begin
    it = new;
    $display("%0d", it.value);
  end
  initial counts["a"] = 1;
  always $display("for ever");
endmodule
