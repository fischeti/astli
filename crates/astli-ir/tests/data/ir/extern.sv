// An `extern` module is a cell or a macro a library holds, so its Verilog is
// an instance of it by the name declared, whatever its parameters, with those
// that are not at their defaults. It is not printed itself. An instance
// Verilog cannot write, for a type given, an unpacked array or an interface,
// is an error.
interface bus_if;
  logic valid;
endinterface

extern module sram #(
  parameter int unsigned NumWords = 128,
  parameter int unsigned Width = 8,
  parameter Init = "none",
  localparam int unsigned Addr = $clog2(NumWords)
) (
  input logic clk_i, we_i,
  input logic [Addr-1:0] addr_i,
  input logic [Width-1:0] wdata_i,
  output logic [Width-1:0] rdata_o
);

extern module \mux.2 (input logic a, b, s, output logic y);

extern module typed #(parameter type T = logic) (input T a, output T y);

extern module unpacked (input logic a[2], output logic y);

extern module bussed (bus_if bus, output logic y);

module refused_type (input logic [1:0] a, output logic [1:0] y);
  typed #(.T(logic [1:0])) u_typed (.a, .y);
endmodule

module refused_ports (input logic a[2], output logic x, y);
  bus_if bus ();
  assign bus.valid = a[0];
  unpacked u_unpacked (.a, .y(x));
  bussed u_bussed (.bus, .y);
endmodule

module top (
  input logic clk_i, we_i,
  input logic [7:0] addr_i,
  input logic [7:0] wdata_i,
  input logic pins_i[2],
  output logic [7:0] small_o, large_o,
  output logic [1:0] many_o, types_o,
  output logic y_o, z_o, w_o, one_o
);
  sram u_small (.addr_i(addr_i[6:0]), .rdata_o(small_o), .*);
  sram #(.NumWords(256), .Init("ones")) u_large (.rdata_o(large_o), .*);
  \mux.2 u_mux (.a(small_o[0]), .b(large_o[0]), .s(we_i), .y(y_o));
  sram #(.NumWords(2), .Width(1)) u_many[1:0] (
    .clk_i, .we_i, .addr_i(addr_i[0]), .wdata_i(wdata_i[1:0]), .rdata_o(many_o)
  );
  typed u_typed (.a(we_i), .y(one_o));
  refused_type u_type (.a(addr_i[1:0]), .y(types_o));
  refused_ports u_ports (.a(pins_i), .x(z_o), .y(w_o));
endmodule
