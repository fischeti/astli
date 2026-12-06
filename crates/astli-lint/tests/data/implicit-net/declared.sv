// Not reported: a name declared above its use, a port, a name a package
// brings, a `.name` connection, which declares nothing, a name a macro
// writes, any name where `default_nettype none` lets none be declared, and
// one a declaration below declares twice: `check` reports the last two.
`define TIE .q_o(tied)

package widths_pkg;
  parameter logic [7:0] Mask = 8'h0f;
endpackage

module sub (input logic [7:0] d_i, output logic q_o);
  assign q_o = d_i[0];
endmodule

module declared
  import widths_pkg::*;
(
  input logic [7:0] d_i,
  output logic q_o
);
  logic linked;
  sub u_ports (.d_i(d_i), .q_o(q_o));
  sub u_package (.d_i(Mask), .q_o(linked));
  sub u_name (.d_i, .q_o());
  sub u_macro (.d_i(d_i), `TIE);
endmodule

`default_nettype none
module strict (input logic [7:0] d_i);
  sub u_sub (.d_i(d_i), .q_o(spare));
  assign other = d_i[0];
endmodule
`default_nettype wire

// A declaration below the use declares the name twice, which `check`
// reports.
module twice (input logic [7:0] d_i);
  sub u_sub (.d_i(d_i), .q_o(late));
  wire late;
endmodule
