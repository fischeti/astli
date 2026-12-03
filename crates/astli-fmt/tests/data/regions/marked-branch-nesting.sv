// Branches establish their own two or three levels, including after an elsif.
module irq_capture (
`ifdef ASYNC_IRQ
  // > External inputs
      // > Interrupt pins
        // > Edge detectors
input logic rise_i,
input logic fall_i,
      // > Clocks
input logic async_clk_i,
`elsif SYNC_IRQ
  // > Synchronous inputs
    // > Interrupt bus
input logic [7:0] irq_i,
`else
  // > Test inputs
input logic test_irq_i,
`endif
input logic rst_ni,
output logic pending_o
);
endmodule

// Entering an inner conditional ends the open sections of the outer branch.
module interrupt_state;
`ifdef HAS_INTERRUPTS
  // > Status
    // > Pending state
      // > Bank zero
logic [7:0] pending_q;
`ifdef HAS_BANK_ONE
  // > Extension
    // > Bank one
logic [7:0] pending_hi_q;
`endif
logic         irq_active;
`else
logic         bypass;
`endif
logic         wakeup;
endmodule
