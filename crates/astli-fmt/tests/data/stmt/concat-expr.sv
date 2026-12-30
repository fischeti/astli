// A concatenation takes no space inside its braces, and a replication's count
// stands against them, written as inside `[…]`. One that does not fit packs its elements under the
// first; where they would pass the width, or start past half of it, it breaks
// after `{`, packs them a continuation in, and closes on a line of its own.
module m;
  assign a = { b , c[3:0] };
  assign d = { 4 { e } };
  assign g = {XLEN - 12 {h[31]}};
  assign data_o = {parity_bit_q, data_payload_q[31:0], header_valid_q, header_q[7:0], tail_q, crc_q[15:0]};
  assign concatenated_output_bus_for_downstream_consumer = {upstream_valid_q, upstream_data_q,
      upstream_last_q};
  logic [{2{1'b1}}:0] f;
  // Each comment starts a line, on which the entry after it still fits.
  assign io_data = io_opcode_is_widening == |io_vs1_sew ? {/* low */ &select ? io_vs1[63:56] : io_vs2[63:56], io_vs1_and_vs2_reduced_low_bits_q} : io_data_q;
  assign io_data = {io_vs1_and_vs2_reduced_low_bits, /* low */ select_q ? io_vs1_data[63:56] : io_vs2_data[63:56], io_vs2_low_bits_q};
endmodule
