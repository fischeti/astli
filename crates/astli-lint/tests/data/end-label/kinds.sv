// Each construct whose closing keyword takes a label is missing it, and the
// fix adds the name its header gives: the last of a qualified one, and `new`
// for a constructor.
module counter;
  function automatic int next(int i);
    return i + 1;
  endfunction
  task automatic tick;
  endtask
endmodule

macromodule wrapper;
endmodule

interface bus_if;
endinterface

program test;
endprogram

package types_pkg;
  class item;
    function new();
    endfunction
    extern function void show();
  endclass
  function void item::show();
  endfunction
endpackage

checker stable_check(logic a);
endchecker

primitive buffer(output o, input i);
  table
    0 : 0;
    1 : 1;
  endtable
endprimitive

config cfg;
  design work.counter;
endconfig
