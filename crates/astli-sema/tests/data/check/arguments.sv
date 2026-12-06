// A call is held to what its subroutine takes: no more arguments by
// position than it has formals, a name only of a formal and only once, and
// a value for each formal without a default.
module t;
  function automatic int f(int a, int b = 1);
    return a + b;
  endfunction
  task automatic tk(input int a);
  endtask
  task automatic out(input int a, output int o);
    o = a;
  endtask
  int x;
  initial begin
    x = f(1, 2, 3);
    x = f();
    x = f(, 2);
    x = f(.a(1), .c(2));
    x = f(.a(1), .a(2));
    tk();
    x = f(1);
    x = f(.a(1), .b());
    x = f(1, );
    out(1);
    out(1, x);
    out(.a(1), .o(x));
  end
endmodule

// A method, through a handle, `this` or `super`, a static one through its
// class, and a constructor through `super.new`. `new` alone constructs
// whatever it is assigned to.
class base;
  function new(string name, int id = 0);
  endfunction
  function void put(int v, bit last = 0);
  endfunction
  static function base make(string name);
    return null;
  endfunction
  extern function int get(int at, int fallback = 0);
endclass

function int base::get(int at, int fallback);
  return fallback;
endfunction

class derived extends base;
  mailbox #(int) box;
  function new(string name);
    super.new(name);
    box = new();
  endfunction
  function void call(base other);
    put(1);
    this.put();
    super.put(1, 1, 1);
    other.put(.v(1), .w(2));
    void'(other.get(1));
    void'(other.get());
    void'(base::make());
  endfunction
endclass

// A DPI import's formals are held as a function's.
import "DPI-C" function int c_add(input int a, input int b);

module dpi;
  int x;
  initial x = c_add(1);
endmodule

// What `randomize() with` constrains, a call of a system task, a built-in
// method and a method through a handle sema cannot type are not judged.
class packet;
  rand int len;
  function int limit(int a);
    return a;
  endfunction
endclass

module unjudged;
  packet p;
  int q[$];
  initial begin
    void'(p.randomize() with { len < limit(); });
    $display();
    q.push_back(1);
    q.delete();
  end
endmodule

// Of a package declared twice, which one a compiler keeps is a guess,
// and so are the formals of what it declares.
package twice_pkg;
  function automatic int g(int a);
    return a;
  endfunction
endpackage

package twice_pkg;
  function automatic int g(int a, int b);
    return a;
  endfunction
endpackage

module guessed;
  int x;
  initial x = twice_pkg::g(1);
endmodule
