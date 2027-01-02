// A cast to what the object isn't is an error, and a handle of none ends the run where it is used.
module top;
  class node;
    int value = 1;
    node next;
  endclass
  class leaf extends node;
  endclass
  initial begin
    automatic node first = new();
    automatic leaf end_of_it;
    $cast(end_of_it, first);
    $display("%0d %b", first.value, first.next == null);
    $display("%0d", first.next.value);
    $display("not reached");
  end
endmodule
