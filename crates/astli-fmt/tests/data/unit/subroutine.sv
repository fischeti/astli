// A function or task is laid out like a module, but its arguments follow
// its name with no space, as they do in a call, and stay on the line if they
// fit, unless a directive among them needs lines of its own; broken, they
// align as a module's ports do, whether or not a directive is among them. A
// prototype is its header alone. A method defined outside where it is
// declared, named through its class or an interface port, has no space around
// the `::` or the `.`.
package p;
function automatic logic [7:0] add (logic [7:0] a, logic [7:0] b);
    return a + b;
      endfunction : add
task t; input int a; @(posedge clk); endtask
task automatic drive(input logic [31:0] address, input logic [31:0] write_data, output bit write_accepted);
endtask
class c;
extern virtual function int f(input int a, output b);
  pure virtual task run ( );
  virtual function :initial  : final int g(); return 1; endfunction
function new(string name = "c", uvm_component parent = null, int unsigned depth = 4, bit verbose = 0);
  super.new(name, parent);   // the base
endfunction
endclass
function int w(int a, logic [7:0] bb = 1,
`ifdef WIDE
  int b = 2,
`endif
  int c = 3);
endfunction
function void c :: f();
endfunction
function automatic void s(ref   static  logic a,r, const  ref int c); endfunction
import "DPI-C" context function int dpi_f(input int a);
endpackage
module mem (interface a);
task a . Read; endtask
function void a .bar(int i); endfunction
endmodule
