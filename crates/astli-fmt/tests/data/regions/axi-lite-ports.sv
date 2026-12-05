// AXI channel regions nest inside the module's port list.
module axi_lite_ports (
input logic clk_i,
input logic rst_ni,

  // AXI4-Lite
    // AW - Write address
      input logic [31:0] s_axi_awaddr_i,
      input logic [2:0] s_axi_awprot_i,
      input logic s_axi_awvalid_i,
      output logic s_axi_awready_o,

    // W - Write data
      input logic [31:0] s_axi_wdata_i,
      input logic [3:0] s_axi_wstrb_i,
      input logic s_axi_wvalid_i,
      output logic s_axi_wready_o,

    // B - Write response
      output logic [1:0] s_axi_bresp_o,
      output logic s_axi_bvalid_o,
      input logic s_axi_bready_i,

    // AR - Read address
      input logic [31:0] s_axi_araddr_i,
      input logic [2:0] s_axi_arprot_i,
      input logic s_axi_arvalid_i,
      output logic s_axi_arready_o,

    // R - Read data
      output logic [31:0] s_axi_rdata_o,
      output logic [1:0] s_axi_rresp_o,
      output logic s_axi_rvalid_o,
      input logic s_axi_rready_i,

output logic irq_o
);
endmodule : axi_lite_ports
