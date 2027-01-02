// What a class has to define: no object is of a `virtual` or an interface
// class, and any other defines what it declares, inherits or implements
// `pure` or `extern`, in the class or after it in its scope, and no method
// every class has. A `constraint` with no body but no `extern` is empty.
package p;
  virtual class shape;
    pure virtual function int area();
    pure virtual function int edges();
    pure constraint positive;
    virtual function string name();
      return "shape";
    endfunction
  endclass

  interface class printable;
    pure virtual function void print();
  endclass

  interface class both extends printable;
    pure virtual function void save();
  endclass

  // Abstract still, so it may leave what it inherits.
  virtual class polygon extends shape;
    virtual function int area();
      return 0;
    endfunction
    pure virtual function string name();
  endclass

  class square extends polygon implements both;
    rand int side;
    constraint positive { side > 0; }
    extern virtual function int edges();
    virtual function string name();
      return "square";
    endfunction
    virtual function void print();
    endfunction
    virtual function void save();
    endfunction
  endclass

  function int square::edges();
    return 4;
  endfunction

  // Inherits all it needs.
  class tile extends square;
  endclass

  class blob extends polygon implements both;
    virtual function void save();
    endfunction
  endclass

  class plain;
    pure virtual function void f();
    extern function void g();
    extern constraint c;
    constraint d;
    extern function new();
    function int randomize();
      return 1;
    endfunction
    extern function void rand_mode(bit on);
  endclass

  function plain::new();
  endfunction

  function void plain::rand_mode(bit on);
  endfunction

  // Past a class no file declares, any of it may be defined.
  class from_unknown extends nowhere implements printable;
  endclass

  class outer;
    class inner;
      extern function void f();
      extern function void g();
    endclass
  endclass

  function void outer::inner::f();
  endfunction

  class factory #(type T = shape);
    static function T create();
      T made = new;
      return made;
    endfunction
  endclass

  function automatic void objects();
    square s = new;
    shape a = s;
    shape b = new;
    printable c;
    c = new();
    c = s;
  endfunction
endpackage

// Nobody knows yet whether the block is built.
module m #(parameter bit On = 0);
  if (On) begin : gen_on
    class late;
      extern function void f();
    endclass
  end
endmodule
