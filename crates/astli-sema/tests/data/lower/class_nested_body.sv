// A method defined outside its class is found through the classes around it.
package p;
  class outer;
    class inner;
      extern function int f();
    endclass
  endclass

  function int outer::inner::f();
    return 1;
  endfunction
endpackage
