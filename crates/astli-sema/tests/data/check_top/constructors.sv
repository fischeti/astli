// A constructor called through its class, `C::new`, makes a handle to that
// class, with arguments or without, and whether the class declares its
// `function new` or not; a derived class's converts to its base's.
class Base;
  function new();
  endfunction
endclass

class Derived extends Base;
  int n;
  function new(int n = 0);
    this.n = n;
  endfunction
endclass

class Plain;
endclass

class Param #(int W = 1);
  function new();
  endfunction
endclass

module top;
  initial begin
    Base b;
    Derived d;
    Plain p;
    Param #(4) q;
    logic l;
    b = Base::new;
    b = Base::new();
    d = Derived::new(1);
    b = Derived::new;
    p = Plain::new;
    q = Param#(4)::new;
    l = Base::new;
  end
endmodule
