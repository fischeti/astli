// CV32E40P with one memory of 128 KiB that answers in the next cycle. The program
// is loaded through the ports, and ends with a write to 0x1000_0004.
// `sum_o` depends on every access, in order.
module bench (
  input  logic clk_i,
               rst_ni,
  input  logic load_en_i,
  input  logic [31:0] load_addr_i,
  input  logic [63:0] load_data_i,
  output logic        done_o,
  output logic [31:0] sum_o
);
  logic [31:0] mem[32768];
  logic        i_req, i_rv, d_req, d_rv, d_we;
  logic [3:0]  d_be;
  logic [31:0] i_addr, i_rd, d_addr, d_wd, d_rd;
  cv32e40p_core i_core (
    .clk_i,
    .rst_ni,
    .pulp_clock_en_i    (1'b1),
    .scan_cg_en_i       (1'b0),
    .boot_addr_i        (32'h0),
    .mtvec_addr_i       (32'h0),
    .dm_halt_addr_i     (32'h0),
    .hart_id_i          (32'h0),
    .dm_exception_addr_i(32'h0),
    .instr_req_o        (i_req),
    .instr_gnt_i        (1'b1),
    .instr_rvalid_i     (i_rv),
    .instr_addr_o       (i_addr),
    .instr_rdata_i      (i_rd),
    .data_req_o         (d_req),
    .data_gnt_i         (1'b1),
    .data_rvalid_i      (d_rv),
    .data_we_o          (d_we),
    .data_be_o          (d_be),
    .data_addr_o        (d_addr),
    .data_wdata_o       (d_wd),
    .data_rdata_i       (d_rd),
    .apu_busy_o         (),
    .apu_req_o          (),
    .apu_gnt_i          (1'b0),
    .apu_operands_o     (),
    .apu_op_o           (),
    .apu_flags_o        (),
    .apu_rvalid_i       (1'b0),
    .apu_result_i       ('0),
    .apu_flags_i        ('0),
    .irq_i              ('0),
    .irq_ack_o          (),
    .irq_id_o           (),
    .debug_req_i        (1'b0),
    .debug_havereset_o  (),
    .debug_running_o    (),
    .debug_halted_o     (),
    .fetch_enable_i     (1'b1),
    .core_sleep_o       ()
  );
  logic io;
  assign io = d_req & d_addr[28];
  always_ff @(posedge clk_i) begin
    if (load_en_i) begin
      mem[{load_addr_i[16:3], 1'b0}] <= load_data_i[31:0];
      mem[{load_addr_i[16:3], 1'b1}] <= load_data_i[63:32];
    end else if (d_req & d_we & ~io) begin
      for (int unsigned b = 0;
           b < 4;
           b++) if (d_be[b]) mem[d_addr[16:2]][8*b +: 8] <= d_wd[8*b +: 8];
    end
    if (i_req) i_rd <= mem[i_addr[16:2]];
    if (d_req & ~d_we) d_rd <= mem[d_addr[16:2]];
  end
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) begin
      i_rv   <= 1'b0;
      d_rv   <= 1'b0;
      done_o <= 1'b0;
      sum_o  <= '0;
    end else begin
      i_rv <= i_req;
      d_rv <= d_req;
      if (io & d_we & d_addr[2]) done_o <= 1'b1;
      if (d_req) sum_o <= {sum_o[30:0], sum_o[31]} ^ d_addr ^ (d_we ? d_wd : 32'h0);
    end
  end
endmodule
