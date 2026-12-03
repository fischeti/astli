// Interface ports leave the direction unwritten, even in a table of their own.
interface bus_if;
  logic data;
  modport host(input data);
endinterface

module manual_interfaces (
  input logic clk_i,

  // Bus interfaces
    bus_if.host axi_s,
    bus_if.host apb_s,

  output logic irq_o
);
endmodule

// Blank lines do not make a table of inherited directions eligible.
module implicit_ports (
  input logic seed_i,
  // Clocks

    logic clk_i,
    logic pclk_i,

  logic rst_ni
);
endmodule

// A new table may still have parameter rows without keywords.
module implicit_parameters #(
  parameter int Seed=1,

  // Buffer depths
    ReadDepth=8,
    WriteDepth=4,

  FinalDepth=2
) ();
endmodule

// A multilined explanation does not change eligibility.
module commented_table (
  input logic seed_i,
  /* Shared direction.

     Continued explanation. */
  // Shares the direction column above.
    logic data_i,
  logic ready_i
);
endmodule

// A skipped row does not make the header's other directions explicit.
module skipped_table (
  input logic seed_i,
  (* astli_fmt_skip *) logic  raw_i,
  // Data
    logic valid_i,
    logic ready_i,
  logic last_i
);
endmodule

// A port with an inherited direction in any branch rules out ordinary headings.
module branch_tables (
  input logic seed_i,
`ifdef HAS_BUS
  // Bus pins with explicit directions
    input logic a_i,
    input logic b_i,
`else
  // Bus pins
    logic valid_i,
    logic ready_i,
`endif
  output logic irq_o
);
endmodule

// Marked headings also work with interface ports.
module nested_tables (
  input logic seed_i, // Seed direction.

  // > Buses
    // > AXI
      // > AW
        bus_if.host aw_s,
      // > W
        bus_if.host w_s,
    // > APB
      bus_if.host apb_s,

  output logic irq_o
);
endmodule
