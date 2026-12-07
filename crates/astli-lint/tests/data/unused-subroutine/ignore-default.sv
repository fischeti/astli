// By default, a subroutine whose name contains `unused` in any case is
// meant not to be called.
module m;
  function automatic void unused_debug();
  endfunction

  task automatic UNUSED_dump;
  endtask

  function automatic void spare();
  endfunction
endmodule
