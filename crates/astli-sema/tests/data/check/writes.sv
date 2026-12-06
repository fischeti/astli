// What a procedure, a continuous assignment, an output connection or an
// output argument writes must be writable. An input that is a variable is
// driven by its connection alone: one declared `var`, or a non-ANSI port
// its body declares a variable, is reported wherever its definition writes
// it. An input that is a net, written by a continuous assignment, is not,
// nor one read by a `const ref` or as `$urandom`'s seed.
module sink (output logic o);
  assign o = 1'b0;
endmodule

typedef struct packed {
  logic a;
  logic b;
} pair_t;

module inputs (
  input var logic a,
  input var logic [3:0] v,
  input var pair_t p,
  input logic n,
  output logic b
);
  logic seed;
  task automatic set(output logic q);
    q = 1'b1;
  endtask
  function automatic logic peek(const ref logic r);
    return r;
  endfunction
  always_comb begin
    a = 1'b0;
    v[1] = 1'b0;
    p.a = 1'b0;
    b = peek(a);
  end
  assign v[0] = 1'b1;
  assign n = 1'b0;
  sink u_sink (.o(a));
  initial begin
    set(v[2]);
    v[3]++;
    seed = 1'($urandom(v));
  end
endmodule

module old_inputs (a, b);
  input a;
  output b;
  logic a;
  logic b;
  always_comb begin
    a = 1'b0;
    b = a;
  end
endmodule

// An input of a generate block no top is known to build is a warning.
module maybe #(parameter bit On = 1'b1) (input var logic a);
  if (On) begin : g_on
    assign a = 1'b0;
  end
endmodule

// A `ref` argument shares an input rather than writing it, and a member of
// what a type parameter gives may be an object's, which a write changes
// rather than the input.
module shared #(type T = logic) (input var logic a, input var T x);
  task automatic touch(ref logic r);
  endtask
  initial begin
    touch(a);
    x.f = 1'b1;
  end
endmodule

package constants_pkg;
  localparam int Shared = 1;
endpackage

// A constant is written nowhere: a parameter, a local parameter, a
// `specparam`, an enum member, a genvar outside its loop's header, a `const
// ref` argument, and a `const` variable but where it is declared, or a
// class's declared without a value, in its constructor; a package's too. A
// `ref` argument may write what it shares, so it may share no constant.
module constants #(parameter int Q = 2) ();
  localparam int P = 1;
  specparam S = 3;
  typedef enum logic {Off, On} state_e;
  const int c = 4;
  const int d = 5;
  genvar i;
  for (i = 0; i < 2; i++) begin : g_loop
  end
  for (genvar j = 0; j < 2; j++) begin : g_header
  end
  function automatic int read(const ref int r);
    r = 1;
    return r;
  endfunction
  task automatic share(ref int r);
  endtask
  initial begin
    share(c);
    constants_pkg::Shared = 2;
    P = 2;
    Q = 3;
    S = 4;
    On = Off;
    c = 5;
    c++;
  end
  assign P = 2;
  assign Q = 3;
  assign S = 4;
  assign Off = On;
  assign i = 1;
  assign d = 6;
endmodule

class consts;
  const int size;
  const int max_size = 8;
  static const int Limit = 4;
  int count;
  function new();
    size = 2;
    max_size = 4;
  endfunction
  function void grow();
    size = 3;
    Limit = 5;
  endfunction
endclass

// A member of a constant whose type a type parameter gives may be an
// object's, which a write changes rather than the constant.
class holder #(type T = int);
  const T h;
  function new(T x);
    h = x;
  endfunction
  function void touch();
    h.x = 1;
  endfunction
endclass

// What is written is a variable or a net, a select or a member of one, or a
// concatenation, a pattern or a stream of them: a literal, a call or an
// operator is reported where it is written to, connected to an output or
// given to an output or `ref` argument. An output left unconnected is not,
// nor a member of the object a `const` handle refers to.
module pair (output logic [1:0] o);
  assign o = 2'b0;
endmodule

module lvalues;
  function automatic logic f();
    return 1'b0;
  endfunction
  task automatic tk(output logic q);
    q = 1'b1;
  endtask
  task automatic tr(ref logic q);
  endtask
  typedef struct packed {
    logic m;
    logic n;
  } s_t;
  logic x, y, c, d;
  logic [7:0] a, b;
  s_t s;
  int seed;
  const consts handle = new;
  always_comb begin
    {x, 1'b0} = 2'b0;
    f() = 1'b1;
    (x & y) = 1'b1;
    {2{y}} = 2'b0;
  end
  pair u_op (.o(x | y));
  pair u_cat (.o({c, d}));
  pair u_open (.o());
  initial begin
    tk(x & y);
    tk(1'b0);
    tr(x | y);
    {a, b[3:0], s.m} = '0;
    '{a, b} = '{8'd1, 8'd2};
    {>>{a, b}} = 16'd0;
    seed = $random(seed);
    seed = $random(42);
    seed = $urandom(42);
    tk(b[0]);
    b[1]++;
    handle.count = 1;
  end
endmodule
