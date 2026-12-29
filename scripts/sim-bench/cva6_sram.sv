// The memory macro of the PULP libraries, which their synthesis files leave
// out.
module tc_sram #(
  parameter int unsigned NumWords  = 1024,
                         DataWidth = 128,
                         ByteWidth = 8,
                         NumPorts  = 2,
                         Latency   = 1,
  parameter     SimInit     = "none",
  parameter bit PrintSimCfg = 1'b0,
  parameter     ImplKey     = "none",
  parameter     FPGAImplKey = "auto",
  parameter int unsigned AddrWidth = (NumWords > 32'd1) ? $clog2(NumWords) : 32'd1,
  parameter int unsigned BeWidth   = (DataWidth + ByteWidth - 32'd1) / ByteWidth,
  parameter type         addr_t    = logic [AddrWidth-1:0],
                         data_t    = logic [DataWidth-1:0],
                         be_t      = logic [BeWidth-1:0]
) (
  input  logic clk_i,
               rst_ni,
  input  logic [NumPorts-1:0] req_i,
         we_i,
  input  addr_t [NumPorts-1:0] addr_i,
  input  data_t [NumPorts-1:0] wdata_i,
  input  be_t [NumPorts-1:0]   be_i,
  output data_t [NumPorts-1:0] rdata_o
);
  logic [DataWidth-1:0] mem[NumWords];
  always_ff @(posedge clk_i) begin
    for (int unsigned p = 0; p < NumPorts; p++) if (req_i[p]) begin
      if (we_i[p]) begin
        for (int unsigned b = 0;
             b < DataWidth;
             b++) if (be_i[p][b/ByteWidth]) mem[addr_i[p]][b] <= wdata_i[p][b];
      end else rdata_o[p] <= mem[addr_i[p]];
    end
  end
endmodule
