// CVA6 with an AXI memory of 128 KiB. The program is loaded through the ports,
// and ends with a write to 0x1000_0004. `sum_o` depends on every write, in
// order.
module bench (
  input  logic clk_i,
               rst_ni,
  input  logic load_en_i,
  input  logic [31:0] load_addr_i,
  input  logic [63:0] load_data_i,
  output logic        done_o,
  output logic [31:0] sum_o
);
  localparam config_pkg::cva6_cfg_t Cfg = build_config_pkg::build_config(cva6_config_pkg::cva6_cfg);
  typedef struct packed {
    logic [Cfg.AxiIdWidth-1:0]   id;
    logic [Cfg.AxiAddrWidth-1:0] addr;
    logic [7:0] len;
    logic [2:0] size;
    logic [1:0] burst;
    logic       lock;
    logic [3:0] cache;
    logic [2:0] prot;
    logic [3:0] qos;
    logic [3:0] region;
    logic [Cfg.AxiUserWidth-1:0] user;
  } ar_t;
  typedef struct packed {
    logic [Cfg.AxiIdWidth-1:0]   id;
    logic [Cfg.AxiAddrWidth-1:0] addr;
    logic [7:0] len;
    logic [2:0] size;
    logic [1:0] burst;
    logic       lock;
    logic [3:0] cache;
    logic [2:0] prot;
    logic [3:0] qos;
    logic [3:0] region;
    logic [5:0] atop;
    logic [Cfg.AxiUserWidth-1:0] user;
  } aw_t;
  typedef struct packed {
    logic [Cfg.AxiDataWidth-1:0]   data;
    logic [Cfg.AxiDataWidth/8-1:0] strb;
    logic last;
    logic [Cfg.AxiUserWidth-1:0] user;
  } w_t;
  typedef struct packed {
    logic [Cfg.AxiIdWidth-1:0] id;
    logic [1:0] resp;
    logic [Cfg.AxiUserWidth-1:0] user;
  } b_t;
  typedef struct packed {
    logic [Cfg.AxiIdWidth-1:0]   id;
    logic [Cfg.AxiDataWidth-1:0] data;
    logic [1:0] resp;
    logic       last;
    logic [Cfg.AxiUserWidth-1:0] user;
  } r_t;
  typedef struct packed {
    aw_t  aw;
    logic aw_valid;
    w_t   w;
    logic w_valid;
    logic b_ready;
    ar_t  ar;
    logic ar_valid;
    logic r_ready;
  } req_t;
  typedef struct packed {
    logic aw_ready;
    logic ar_ready;
    logic w_ready;
    logic b_valid;
    b_t   b;
    logic r_valid;
    r_t   r;
  } resp_t;
  req_t  req;
  resp_t rsp;
  cva6 #(
    .axi_ar_chan_t(ar_t),
    .axi_aw_chan_t(aw_t),
    .axi_w_chan_t (w_t),
    .b_chan_t     (b_t),
    .r_chan_t     (r_t),
    .noc_req_t    (req_t),
    .noc_resp_t   (resp_t)
  ) i_core (
    .clk_i,
    .rst_ni,
    .boot_addr_i     (64'h8000_0000),
    .hart_id_i       ('0),
    .irq_i           ('0),
    .ipi_i           (1'b0),
    .time_irq_i      (1'b0),
    .debug_req_i     (1'b0),
    .clic_irq_valid_i(1'b0),
    .clic_irq_id_i   ('0),
    .clic_irq_level_i('0),
    .clic_irq_priv_i (riscv::PRIV_LVL_M),
    .clic_irq_v_i    (1'b0),
    .clic_irq_vsid_i ('0),
    .clic_irq_shv_i  (1'b0),
    .clic_irq_ready_o(),
    .clic_kill_req_i (1'b0),
    .clic_kill_ack_o (),
    .rvfi_probes_o   (),
    .cvxif_req_o     (),
    .cvxif_resp_i    ('0),
    .noc_req_o       (req),
    .noc_resp_i      (rsp)
  );

  logic [63:0] mem[16384];
  function automatic logic [31:0] next(
    logic [31:0] a,
    logic [7:0]  len,
    logic [2:0]  size,
    logic [1:0]  burst
  );
    logic [31:0] n, m;
    n = a + (32'd1 << size);
    m = ((32'(len) + 32'd1) << size) - 32'd1;
    return burst == 2'b10 ? (a & ~m) | (n & m) : burst == 2'b00 ? a : n;
  endfunction
  // Reads: one burst at a time.
  logic        r_busy, r_v;
  ar_t         ar_q;
  logic [31:0] ra;
  logic [7:0]  rcnt;
  logic [63:0] rdata;
  logic        rlast;
  logic        r_go;
  assign r_go = r_busy & (~r_v | req.r_ready) & ~(r_v & rlast);
  // Writes: one burst at a time.
  logic        w_busy, b_v, wio;
  aw_t         aw_q;
  logic [31:0] wa;
  logic        w_go;
  assign w_go = w_busy & ~b_v & req.w_valid;
  always_comb begin
    rsp          = '0;
    rsp.ar_ready = ~r_busy;
    rsp.r_valid  = r_v;
    rsp.r.id     = ar_q.id;
    rsp.r.data   = rdata;
    rsp.r.last   = rlast;
    rsp.aw_ready = ~w_busy;
    rsp.w_ready  = w_busy & ~b_v;
    rsp.b_valid  = b_v;
    rsp.b.id     = aw_q.id;
  end
  always_ff @(posedge clk_i) begin
    if (load_en_i) mem[load_addr_i[16:3]] <= load_data_i;
    else if (w_go & ~wio) for (
        int unsigned b = 0;
        b < 8;
        b++
    ) if (req.w.strb[b]) mem[wa[16:3]][8*b +: 8] <= req.w.data[8*b +: 8];
    if (r_go) rdata <= mem[ra[16:3]];
  end
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) begin
      r_busy <= 1'b0;
      r_v    <= 1'b0;
      rlast  <= 1'b0;
      ar_q   <= '0;
      ra     <= '0;
      rcnt   <= '0;
      w_busy <= 1'b0;
      b_v    <= 1'b0;
      wio    <= 1'b0;
      aw_q   <= '0;
      wa     <= '0;
      done_o <= 1'b0;
      sum_o  <= '0;
    end else begin
      if (~r_busy) begin
        if (req.ar_valid) begin
          r_busy <= 1'b1;
          ar_q   <= req.ar;
          ra     <= req.ar.addr[31:0];
          rcnt   <= req.ar.len;
        end
      end else begin
        if (r_v & req.r_ready) begin
          r_v <= 1'b0;
          if (rlast) begin
            r_busy <= 1'b0;
            rlast  <= 1'b0;
          end
        end
        if (r_go) begin
          r_v   <= 1'b1;
          rlast <= rcnt == 0;
          rcnt  <= rcnt - 8'd1;
          ra    <= next(ra, ar_q.len, ar_q.size, ar_q.burst);
        end
      end
      if (~w_busy) begin
        if (req.aw_valid) begin
          w_busy <= 1'b1;
          aw_q   <= req.aw;
          wa     <= req.aw.addr[31:0];
          wio    <= ~req.aw.addr[31];
        end
      end else begin
        if (w_go) begin
          wa <= next(wa, aw_q.len, aw_q.size, aw_q.burst);
          if (req.w.last) b_v <= 1'b1;
          if (wio & wa[2]) done_o <= 1'b1;
          sum_o <= {sum_o[30:0], sum_o[31]} ^ wa ^ req.w.data[31:0] ^ req.w.data[63:32];
        end
        if (b_v & req.b_ready) begin
          b_v    <= 1'b0;
          w_busy <= 1'b0;
        end
      end
    end
  end
endmodule
