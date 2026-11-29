// A `return` gives a value only where its function returns one, and must
// there, but in a constructor; it never leaves a `fork`. A function runs in
// no time, so it cannot wait, but a `fork … join_none` it starts may. An
// unnamed block is a scope only where it declares something, so `disable`
// finds a named block inside one that does not.
module m;
  function void f(int a);
    return a;
  endfunction
  function int g(int a);
    fork
      $display("joins");
    join_any
    fork
      #10 $display("apart");
    join_none
    #1;
    @(a);
    wait (a);
    return a;
  endfunction
  function int h();
    return;
  endfunction
  task t;
    fork
      #20;
      return;
    join_none
  endtask
  task u;
    #1;
    return 1;
  endtask
  class c;
    function new();
      return;
    endfunction
  endclass
endmodule

module named_blocks;
  initial begin
    fork
      begin : forked
        #1;
      end
    join_none
    begin
      begin : nested
      end
      ready: #1;
    end
    disable forked;
    disable nested;
    disable ready;
  end
  initial begin : outer
    begin
      begin : inner
      end
    end
    disable inner;
  end
  initial begin
    begin
      int count;
      begin : hidden
      end
    end
    disable hidden;
  end
endmodule
