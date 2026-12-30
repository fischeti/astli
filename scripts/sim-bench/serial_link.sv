// serial_link with its pins looped back: 64-bit writes go out through the pins
// and come in again, and each is answered through them too. It ends once
// 8192 of them have arrived. There is no program, so what is loaded is ignored.
// `sum_o` depends on every write that arrives, in order.
module bench
  import oseda_bench_serial_link_pkg::*;
(
  input  logic clk_i,
               rst_ni,
  input  logic load_en_i,
  input  logic [31:0] load_addr_i,
  input  logic [63:0] load_data_i,
  output logic        done_o,
  output logic [31:0] sum_o
);
  axi_req_t in_req, out_req;
  axi_rsp_t in_rsp, out_rsp;
  logic [slink_reg_pkg::NumChannels-1:0] rcv_clk;
  logic [slink_reg_pkg::NumChannels-1:0][slink_reg_pkg::NumLanes-1:0] pins;
  serial_link_synth i_link (
    .clk_i,
    .rst_ni,
    .clk_sl_i       (clk_i),
    .rst_sl_ni      (rst_ni),
    .clk_reg_i      (clk_i),
    .rst_reg_ni     (rst_ni),
    .testmode_i     (1'b0),
    .axi_in_req_i   (in_req),
    .axi_in_rsp_o   (in_rsp),
    .axi_out_req_o  (out_req),
    .axi_out_rsp_i  (out_rsp),
    .apb_req_i      ('0),
    .apb_rsp_o      (),
    .slink_rcv_clk_i(rcv_clk),
    .slink_rcv_clk_o(rcv_clk),
    .slink_i        (pins),
    .slink_o        (pins),
    .isolated_i     ('0),
    .isolate_o      (),
    .clk_ena_o      (),
    .reset_no       ()
  );

  logic [31:0] aw_q, w_q;
  always_comb begin
    in_req          = '0;
    in_req.aw_valid = 1'b1;
    in_req.aw.addr  = aw_q << 3;
    in_req.aw.size  = 3'd3;
    in_req.w_valid  = 1'b1;
    in_req.w.data   = {w_q * 32'h9e37_79b9, w_q ^ 32'h5bd1_e995};
    in_req.w.strb   = '1;
    in_req.w.last   = 1'b1;
    in_req.b_ready  = 1'b1;
  end

  logic [31:0] arrived_q, waiting_q;
  always_comb begin
    out_rsp          = '0;
    out_rsp.aw_ready = 1'b1;
    out_rsp.w_ready  = 1'b1;
    out_rsp.b_valid  = waiting_q != 0;
  end

  assign done_o = arrived_q[13];
  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) begin
      aw_q      <= '0;
      w_q       <= '0;
      arrived_q <= '0;
      waiting_q <= '0;
      sum_o     <= '0;
    end else begin
      aw_q      <= aw_q + 32'(in_rsp.aw_ready);
      w_q       <= w_q + 32'(in_rsp.w_ready);
      arrived_q <= arrived_q + 32'(out_req.w_valid);
      waiting_q <= waiting_q + 32'(out_req.w_valid) - 32'(out_rsp.b_valid & out_req.b_ready);
      if (out_req.aw_valid) sum_o <= {sum_o[30:0], sum_o[31]} ^ out_req.aw.addr;
      if (out_req.w_valid) begin
        sum_o <= {sum_o[30:0], sum_o[31]} ^ out_req.w.data[63:32] ^ out_req.w.data[31:0];
      end
    end
  end
endmodule
