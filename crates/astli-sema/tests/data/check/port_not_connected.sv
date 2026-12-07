// An interface port, generic or named, and a `ref` port must be connected:
// by position, by name, or by `.*`. `.b()` connects nothing.
interface bus_if;
  logic req;
  modport host (output req);
endinterface

module s (bus_if b, ref logic r);
  assign b.req = r;
endmodule

module g (interface b, bus_if.host h);
endmodule

module t;
  bus_if b ();
  bus_if h ();
  logic r;
  s u_none ();
  s u_by_name (.r(r));
  s u_by_position (b);
  s u_empty (.b(), .r(r));
  s u_all (.b(b), .r(r));
  s u_wildcard (.*);
  s u_implicit (.b, .r);
  g u_generic (.h(h));
  g u_modport (b, h);
endmodule

// In a generate construct, which may never be built, a warning.
module generated #(parameter bit Fast = 0);
  logic r;
  if (Fast) begin : gen_fast
    s u_s (.r(r));
  end
endmodule

// Of a definition declared twice, which ports a compiler sees is a guess.
module twice (input logic a);
endmodule

module twice (bus_if b);
endmodule

module guessed;
  twice u_twice ();
endmodule

// `.*` connects a port only where it finds a name for it.
module nameless;
  logic r;
  s u_wildcard (.*);
endmodule
