// A Snitch cluster, nine cores beside a shared memory, with an AXI memory of
// 64 KiB for its instructions. The program is loaded through the ports, and
// ends with a write to 0x2000_0004. `sum_o` depends on every write that leaves
// the cluster, in order.
module bench
  import snitch_cluster_wrapper_pkg::*;
  import oseda_bench_snitch_cluster_pkg::*;
(
  input  logic clk_i,
               rst_ni,
  input  logic load_en_i,
  input  logic [31:0] load_addr_i,
  input  logic [63:0] load_data_i,
  output logic        done_o,
  output logic [31:0] sum_o
);
  snitch_cluster_inputs_t  to;
  snitch_cluster_outputs_t from;
  snitch_cluster_synth i_cluster (
    .clk_i,
    .rst_ni,
    .debug_req_i          ('0),
    .meip_i               ('0),
    .mtip_i               ('0),
    // It wakes the cores, which then jump to address 0.
    .msip_i               ('1),
    .hart_base_id_i       ('0),
    .cluster_base_addr_i  (48'h1000_0000),
    .cluster_base_offset_i(48'h4_0000),
    .clk_d2_bypass_i      (1'b0),
    .sram_cfg_tcdm_i      ('0),
    .sram_cfg_icache_tag_i('0),
    .sram_cfg_icache_data_i('0),
    .inputs_i             (to),
    .outputs_o            (from)
  );

  // The instructions, one burst at a time.
  logic [511:0]     mem[1024];
  wide_out_ar_chan_t ar_q;
  logic [9:0]       line;
  logic [7:0]       left;
  logic             busy, valid;
  logic [511:0]     data;
  always_ff @(posedge clk_i) begin
    if (load_en_i) mem[load_addr_i[15:6]][64*load_addr_i[5:3] +: 64] <= load_data_i;
    if (busy & ~valid) data <= mem[line];
  end
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) begin
      busy  <= 1'b0;
      valid <= 1'b0;
      ar_q  <= '0;
      line  <= '0;
      left  <= '0;
    end else if (~busy) begin
      if (from.wide_out_req.ar_valid) begin
        busy <= 1'b1;
        ar_q <= from.wide_out_req.ar;
        line <= from.wide_out_req.ar.addr[15:6];
        left <= from.wide_out_req.ar.len;
      end
    end else if (~valid) valid <= 1'b1;
    else if (from.wide_out_req.r_ready) begin
      valid <= 1'b0;
      line  <= line + 10'd1;
      left  <= left - 8'd1;
      busy  <= left != 0;
    end
  end

  // What the cores write, and reads of it, which give 0.
  narrow_out_aw_chan_t aw_q;
  narrow_out_ar_chan_t nar_q;
  logic                writes, written, reads;
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) begin
      aw_q    <= '0;
      nar_q   <= '0;
      writes  <= 1'b0;
      written <= 1'b0;
      reads   <= 1'b0;
      done_o  <= 1'b0;
      sum_o   <= '0;
    end else begin
      if (~writes & from.narrow_out_req.aw_valid) begin
        writes <= 1'b1;
        aw_q   <= from.narrow_out_req.aw;
      end
      if (writes & ~written & from.narrow_out_req.w_valid) begin
        written <= from.narrow_out_req.w.last;
        sum_o   <= {sum_o[30:0], sum_o[31]} ^ aw_q.addr[31:0]
                 ^ from.narrow_out_req.w.data[31:0] ^ from.narrow_out_req.w.data[63:32];
        if (aw_q.addr[31:0] == 32'h2000_0004) done_o <= 1'b1;
      end
      if (written & from.narrow_out_req.b_ready) begin
        writes  <= 1'b0;
        written <= 1'b0;
      end
      if (~reads) begin
        reads <= from.narrow_out_req.ar_valid;
        nar_q <= from.narrow_out_req.ar;
      end else if (from.narrow_out_req.r_ready) reads <= 1'b0;
    end
  end

  always_comb begin
    to                          = '0;
    to.wide_out_resp.ar_ready   = ~busy;
    to.wide_out_resp.r_valid    = valid;
    to.wide_out_resp.r.id       = ar_q.id;
    to.wide_out_resp.r.data     = data;
    to.wide_out_resp.r.last     = left == 0;
    to.narrow_out_resp.aw_ready = ~writes;
    to.narrow_out_resp.w_ready  = writes & ~written;
    to.narrow_out_resp.b_valid  = written;
    to.narrow_out_resp.b.id     = aw_q.id;
    to.narrow_out_resp.ar_ready = ~reads;
    to.narrow_out_resp.r_valid  = reads;
    to.narrow_out_resp.r.id     = nar_q.id;
    to.narrow_out_resp.r.last   = 1'b1;
  end
endmodule

// The memory macro with the pins of its maker, which do nothing here.
module tc_sram_impl #(
  parameter int unsigned NumWords  = 1024,
                         DataWidth = 128,
                         ByteWidth = 8,
                         NumPorts  = 2,
                         Latency   = 1,
  parameter     SimInit     = "none",
  parameter bit PrintSimCfg = 1'b0,
  parameter     ImplKey     = "none",
  parameter type       impl_in_t  = logic,
                       impl_out_t = logic,
  parameter impl_out_t ImplOutSim = '0,
  parameter int unsigned AddrWidth = (NumWords > 32'd1) ? $clog2(NumWords) : 32'd1,
  parameter int unsigned BeWidth   = (DataWidth + ByteWidth - 32'd1) / ByteWidth,
  parameter type         addr_t    = logic [AddrWidth-1:0],
                         data_t    = logic [DataWidth-1:0],
                         be_t      = logic [BeWidth-1:0]
) (
  input  logic      clk_i,
                    rst_ni,
  input  impl_in_t  impl_i,
  output impl_out_t impl_o,
  input  logic [NumPorts-1:0]  req_i,
                               we_i,
  input  addr_t [NumPorts-1:0] addr_i,
  input  data_t [NumPorts-1:0] wdata_i,
  input  be_t [NumPorts-1:0]   be_i,
  output data_t [NumPorts-1:0] rdata_o
);
  assign impl_o = ImplOutSim;
  tc_sram #(
    .NumWords (NumWords),
    .DataWidth(DataWidth),
    .ByteWidth(ByteWidth),
    .NumPorts (NumPorts),
    .Latency  (Latency)
  ) i_sram (
    .clk_i,
    .rst_ni,
    .req_i,
    .we_i,
    .addr_i,
    .wdata_i,
    .be_i,
    .rdata_o
  );
endmodule
