// A manual fold can be the third level of a marked section.
interface irq_reg_bus;
  // > Interrupt registers
    // > Synchronizers
      // Pending bits
        logic [31:0] pending_d;
        logic [31:0] pending_q;
    // > Interrupt masks
logic [31:0] mask_q;
       // > Wakeup logic
logic wakeup_q; /* Software-visible width */ localparam int NumIrqs = 32;

  // > Register bank
        // > Status
            // > Readback
logic [31:0] status_q;
(* astli_fmt_skip *) logic          raw_status;
logic outside;
endinterface

// Port declarations in the body can form nested request and response sections.
module legacy_bus (data_i, valid_i, ready_o);
  // > Bus
    // > Requests
input wire [7:0] data_i;
input wire valid_i;
    // > Responses
output wire ready_o;
logic ready_q;
endmodule
