// An input or inout an instance gives nothing floats. A port with a default
// takes it, `.b()` and a position left empty leave it open on purpose, and
// an output is often left unused on purpose.
module s (
  input  logic a,
  input  logic b,
  input  logic c = 1'b0,
  inout  wire  d,
  output logic o
);
  assign o = a & b & c & d;
endmodule

module t;
  logic x, o1, o2, o3, o4, o5, o6;
  wire d;
  s u_named (.a(x), .d(d), .o(o1));
  s u_positional (x);
  s u_open (.a(x), .b(), .d(d), .o(o3));
  s u_empty (x, , , d, o4);
  s u_wildcard (.*);
  s u_inout (.a(x), .b(x), .o(o5));
  s u_output (.a(x), .b(x), .d(d));
endmodule

// `.*` connects the ports whose names it finds.
module w;
  logic a, b, o;
  wire d;
  s u_all (.*);
endmodule
