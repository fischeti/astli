// What astli does not support, without a top: each cause once, where it
// stands, as a warning, since nothing says the definition is built. A
// region sema leaves unread is one wherever it stands; a construct it does
// not type, only where a check needs the type, here an assignment's sides
// or an operator's operand.
module m (interface bus, input logic clk, input logic [7:0] a, output logic [7:0] y);
  int d [$];
  logic [7:0] q;
  always_ff @(posedge clk) begin
    randsequence (main)
      main : { q <= a; };
    endsequence
  end
  specify
    (a => y) = 1;
  endspecify
  initial begin
    bus.counts[0] = 1;
    // A loop over it adds no cause: its variable has the array's. Which
    // interface a generic port is, only what connects it says.
    foreach (bus.counts[i]) if (i != 0) bus.counts[i] = 0;
  end
  // A method is none: it has a type.
  always_comb q = (d.sum() with (item * 2)) + 8'd1;
  // The function is one cause, however many checks it leaves undone.
  always_comb y = $get_coverage() + 8'd1;
endmodule
