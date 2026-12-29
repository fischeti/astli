module top (
  input wire clk_i,
  input wire we_i,
  input wire [7:0] addr_i,
  input wire [7:0] wdata_i,
  input wire [1:0] pins_i,
  output wire [7:0] small_o,
  output wire [7:0] large_o,
  output wire [1:0] many_o,
  output wire [1:0] types_o,
  output wire y_o,
  output wire z_o,
  output wire w_o,
  output wire one_o
);
  wire [1:0] v12 = {{2{clk_i}}};
  wire [1:0] v14 = {{2{we_i}}};
  wire [1:0] v16 = {{2{addr_i[0]}}};
  sram u_small (
    .clk_i(clk_i),
    .we_i(we_i),
    .addr_i(addr_i[6:0]),
    .wdata_i(wdata_i),
    .rdata_o(small_o)
  );
  sram #(.NumWords(32'd256), .Init(32'd1869505907)) u_large (
    .clk_i(clk_i),
    .we_i(we_i),
    .addr_i(addr_i),
    .wdata_i(wdata_i),
    .rdata_o(large_o)
  );
  \mux.2 u_mux (
    .a(small_o[0]),
    .b(large_o[0]),
    .s(we_i),
    .y(y_o)
  );
  sram #(.NumWords(32'd2), .Width(32'd1)) u_many [1:0] (
    .clk_i(v12),
    .we_i(v14),
    .addr_i(v16),
    .wdata_i(wdata_i[1:0]),
    .rdata_o(many_o)
  );
  typed u_typed (
    .a(we_i),
    .y(one_o)
  );
  refused_type u_type (
    .a(addr_i[1:0]),
    .y(types_o)
  );
  refused_ports u_ports (
    .a(pins_i),
    .x(z_o),
    .y(w_o)
  );
endmodule






// no refused_type
// 31:28: `T` of the `extern` module `typed` is given what no Verilog parameter takes


// no refused_ports
// 37:12: `a` of the `extern` module `unpacked` is not of a packed type
// 38:10: `bus` of the `extern` module `bussed` is an interface


