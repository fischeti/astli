// A name used above its declaration is reported where it is used, with the
// declaration below; one declared above as well, around its scope, is not.
// A forward typedef declares its name from where it stands, a task, a
// block or an instance anywhere in its scope, and the head of `a.b` is not
// reported. A connection to a name not declared yet declares a net, which
// a declaration below in its scope declares twice; in a generate block, the
// net is the block's, apart from the one its module declares below. A
// class's methods, constraints and covergroups see all its members, but an
// initializer only those above it.
logic shadowed;
typedef class later_c;
module m;
  logic y;
  assign y = a & shadowed;
  logic a, shadowed;
  sub u (.i(n), .o());
  wire n;
  initial begin
    later_c handle;
    t();
    $display(blk.held);
    disable blk;
    $dumpvars(0, later);
  end
  initial begin : blk
    logic held;
  end
  task t;
  endtask
  sub later (.i(y), .o());
endmodule

module generated;
  for (genvar i = 0; i < 2; i++) begin : g
    sub s (.i(x), .o());
  end
  logic x;
endmodule

module sub(input logic i, output logic o);
endmodule

class later_c;
endclass

class c;
  function void set();
    count = 1;
  endfunction
  int count;
  int first = second;
  int second;
  constraint limit { count < later; }
  covergroup cg;
    coverpoint later;
  endgroup
  int later;
endclass
