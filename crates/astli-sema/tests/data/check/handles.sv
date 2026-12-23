// A handle takes `null`, or a handle of its class or of one that extends it,
// a shallow copy's among them. Nothing is said past a class no file declares,
// a type parameter or an interface class.
package p;
  class base;
    int n;
  endclass

  class middle extends base;
  endclass

  typedef middle middle_t;

  class derived extends middle_t;
  endclass

  class unrelated;
  endclass

  class from_unknown extends nowhere_declared;
  endclass

  interface class readable;
  endclass

  interface class writable;
  endclass

  interface class both extends readable, writable;
  endclass

  class file extends base implements both;
  endclass

  class pool #(type T = base);
    T held;
    function void put(derived d);
      held = d;
      d = held;
    endfunction
  endclass

  function automatic void takes(base b);
  endfunction

  function automatic void good(base b, derived d, file f, from_unknown u);
    base copy = new d;
    readable r = f;
    writable w = f;
    both rw = f;
    b = null;
    b = d;
    b = new f;
    b = u;
    w = rw;
    takes(d);
  endfunction

  function automatic base bad(base b, derived d, unrelated o);
    int n;
    middle m = b;
    d = new b;
    d = new o;
    b = o;
    d = b;
    takes(o);
    b = new n;
    return o;
  endfunction
endpackage
