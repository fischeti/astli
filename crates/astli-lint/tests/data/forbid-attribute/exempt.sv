// option: names *
// option: allow keep dont_*
// Every attribute is forbidden but those `allow` matches, and the waiver.
module exempt (
  (* clock = "clk_i" *) input logic en_i,
  input logic d_i,
  output logic q_o
);
  (* keep *) logic q;
  (* dont_touch, full_case *) logic r;
  (* keep_hierarchy *) logic s;
  (* astli_allow = "unused-signal" *) logic t;
  assign q_o = d_i;
endmodule
