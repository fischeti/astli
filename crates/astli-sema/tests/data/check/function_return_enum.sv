// An enum written as a function's return type declares its members around
// the function, as it would around a variable of its type.
module m;
  function enum bit {NO, YES} f(input bit a);
    return a ? YES : NO;
  endfunction
  function automatic enum {RED, GREEN} g();
    return GREEN;
  endfunction
  initial if (f(1'b1) == YES && g() != RED) $display("ok");
  initial $display(BLUE);
endmodule
