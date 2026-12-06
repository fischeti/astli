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
