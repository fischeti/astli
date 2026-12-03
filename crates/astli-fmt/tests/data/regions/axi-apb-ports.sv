// The APB heading ends three nested AXI regions at once.
module axi_apb_bridge (
    // Clocks
        input logic axi_aclk_i,
        input logic apb_pclk_i,
        input logic ctrl_clk_i,
    // Resets
        input logic axi_areset_ni,
        input logic apb_preset_ni,
        input logic ctrl_rst_ni,

    // AXI4-Lite target
        // Write
            // AW - Write address
                input logic [31:0] axi_awaddr_i,
                input logic [2:0] axi_awprot_i,
                input logic axi_awvalid_i,
                output logic axi_awready_o,
            // W - Write data
                input logic [31:0] axi_wdata_i,
                input logic [3:0] axi_wstrb_i,
                input logic axi_wvalid_i,
                output logic axi_wready_o,
            // B - Write response
                output logic [1:0] axi_bresp_o,
                output logic axi_bvalid_o,
                input logic axi_bready_i,
        // Read
            // AR - Read address
                input logic [31:0] axi_araddr_i,
                input logic [2:0] axi_arprot_i,
                input logic axi_arvalid_i,
                output logic axi_arready_o,
            // R - Read data
                output logic [31:0] axi_rdata_o,
                output logic [1:0] axi_rresp_o,
                output logic axi_rvalid_o,
                input logic axi_rready_i,

    // APB initiator
        output logic [31:0] apb_paddr_o,
        output logic [2:0] apb_pprot_o,
        output logic apb_psel_o,
        output logic apb_penable_o,
        output logic apb_pwrite_o,
        output logic [31:0] apb_pwdata_o,
        output logic [3:0] apb_pstrb_o,
        input logic [31:0] apb_prdata_i,
        input logic apb_pready_i,
        input logic apb_pslverr_i,

    // Interrupts
        output logic irq_done_o,
        output logic irq_error_o
);
endmodule : axi_apb_bridge
