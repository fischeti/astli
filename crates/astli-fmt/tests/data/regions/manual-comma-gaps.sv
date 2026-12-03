// A blank before a comma does not make an inherited direction explicit.
module implicit_inputs #(parameter int NumSlaves=2, parameter int NumOutstandingTransactions=4) (
  input logic clk_i

  ,
  // AXI handshake
    logic [NumSlaves * NumOutstandingTransactions - 1:0] awready_from_subordinate_ports_by_transaction,
    logic awvalid_i,

  output logic irq_o
);
endmodule

// A blank after a comment is kept even if the comma follows it.
module commented_comma (
  input logic clk_i // Main clock.

  ,
  // AXI handshake
    input logic ready_i,
    input logic valid_i,

  output logic irq_o
);
endmodule

// A blank after a comma survives the move back to the previous port.
module trailing_comma (
  input logic clk_i
  ,

  // Control signals
    input logic enable_i,
    input logic clear_i,

  output logic busy_o
);
endmodule
