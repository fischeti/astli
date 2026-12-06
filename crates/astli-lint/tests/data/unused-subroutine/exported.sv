// A subroutine a modport exports, or DPI does, or a user reaches through
// the interface, is used; so is one that only a package or a class has.
package p;
  function automatic int in_package();
    return 1;
  endfunction
endpackage

class c;
  function void method();
  endfunction
endclass

interface bus_if;
  function automatic void put(int x);
  endfunction

  task automatic get;
  endtask

  function automatic void spare();
  endfunction

  modport mp (import put, import task get);
endinterface

module user (bus_if bus);
  function automatic void callback();
  endfunction

  export "DPI-C" function callback;

  initial bus.put(1);
endmodule

module other (bus_if.mp port);
  initial port.get();
endmodule
