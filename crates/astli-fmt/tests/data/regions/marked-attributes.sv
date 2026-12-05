// Synthesis attributes prefix formatted declarations and do not end a section.
module attributed_ports (
// > Clocks
(* keep = "true" *) input logic core_clk_i,
input logic bus_clk_i,

// > Debug
  // > Outputs
(* mark_debug = "true" *) output logic valid_o,
output logic ready_o
);
// > State
  // > Synchronizers
    // > Stages
(* ASYNC_REG = "TRUE" *) logic [1:0] sync_q;
(* keep = "true" *) logic synced;
// > Debug
(* mark_debug = "true" *) logic valid;
logic ready;
endmodule

// Skipping the whole declaration still ends a region, including nested ones.
module skipped_declarations;
// > State
  // > Registered
logic before_skip;
(* astli_fmt_skip *) logic raw   ;
logic after_skip;

// > Empty
(* astli_fmt_skip *) logic raw_first   ;
logic outside;

// > Next
logic next_state;
endmodule
