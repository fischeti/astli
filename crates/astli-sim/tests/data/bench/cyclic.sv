// What a class can't be run with is told once it is used.
module top;
  class deck;
    randc logic [1:0] card;
    int shown = 3;
  endclass
  initial begin
    automatic deck d = new();
    $display("%0d", d.shown);
    void'(d.randomize());
    $display("not reached");
  end
endmodule
