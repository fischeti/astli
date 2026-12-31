// The arguments and variables of a function or task are its own, so they are
// judged in a package and outside any definition too. What the package itself
// declares is for its importers, an override cannot drop an argument of the
// method it overrides, and a prototype has no body to read one.
package a_pkg;
  logic for_importers;

  function automatic logic [3:0] keep(logic [3:0] x, logic [3:0] spare);
    logic [3:0] left;
    left = x;
    return x;
  endfunction

  function automatic logic excused(logic a, logic unused_b);
    return a;
  endfunction

  task automatic drive(input logic a, output logic q);
    begin
      int n;
      n = 1;
    end
    q = a;
  endtask

  import "DPI-C" function int c_side(int given);

  class base;
    virtual function int get(int at);
      return 0;
    endfunction
    extern function int later(int at);
  endclass

  function int base::later(int at);
    return 1;
  endfunction
endpackage

function automatic logic of_the_unit(logic a, logic b);
  return b;
endfunction
