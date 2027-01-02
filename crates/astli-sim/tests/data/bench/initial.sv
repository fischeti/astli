// What a variable starts as may be what another does, written or not.
module top;
  int never = 3, later = 4;
  int copied = never, sum = copied + later;
  int ready = drawn();

  function automatic int drawn();
    return never + later;
  endfunction

  if (1) begin : gen_inner
    int inner = later;
    initial begin
      static int kept = never, sums[2] = '{never, inner};
      static bit [63:0] swapped = {<<32{never, later}};
      $display("%0d %0d %0d %0d %h", inner, kept, sums[0], sums[1], swapped);
    end
  end

  initial begin
    #1 $display("%0d %0d %0d", copied, sum, ready);
    later = 5;
  end
endmodule
