// Regions group whole port declarations below a non-ANSI header.
module bridge(clk_i, bus_clk_i, rst_ni, data_i, ready_o, test_i, test_o, pad_io);
// > Control
  // > Clocks
(* keep = "true" *) input wire clk_i, bus_clk_i;
  // > Reset
input wire rst_ni;
// > Data
input wire [7:0]
  data_i;
output wire ready_o;
(* astli_fmt_skip *) input wire   test_i;
output wire test_o;
// > Pads
inout wire pad_io;
wire internal;
endmodule

// A hanging continuation could outdent past its heading on the next pass.
module hanging_port(data_i);
  // > Data
      input wire [7:0]
  data_i;
endmodule
