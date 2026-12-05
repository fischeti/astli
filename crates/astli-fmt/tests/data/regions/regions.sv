// Folds preserve nesting inside header lists and module items.
module aplic #(
	// Configuration
		parameter int  IRQ_WIDTH=32
) (
  // Bus
      input logic clk,
      // AXI
          input logic valid,
          output logic [31:0] data,
      input logic ready
);
  logic outside;
  // APLIC connections
    // Interrupt sources
      logic [31:0] irq_pending;
      logic [31:0] irq_enable;

    // AXI interface
      logic axi_valid;
      logic axi_ready;
      logic [31:0] axi_data;
    logic last;
  logic after_region;

  // Last item
    logic tail;

  // Connection lists use the standard layout.
  child u_child (
    .clk_i(clk),
    // AXI
      .axi_valid_i(valid),
      // Data
        .axi_payload_i(data),

      .axi_ready_o(ready),
    .done_o(outside)
  );
endmodule

module empty (
  // No ports
    // They will be added later.
);
endmodule

// An ordinary region can only group declarations.
module mixed_items (output logic ready_o);
  // State and update
    logic ready;
    assign ready_o = ready;
  logic outside;
endmodule
