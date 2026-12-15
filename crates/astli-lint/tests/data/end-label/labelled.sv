// A closing keyword with its label is accepted, and so is a declaration with
// no closing keyword: a prototype, a pure virtual method, a DPI import.
module counter;
  function automatic int next(int i);
    return i + 1;
  endfunction : next
  import "DPI-C" function void dpi_call();
endmodule : counter

package types_pkg;
  virtual class base;
    pure virtual function void show();
    extern task run();
  endclass : base
  task base::run();
  endtask : run
endpackage : types_pkg

extern module ext(input logic a);
