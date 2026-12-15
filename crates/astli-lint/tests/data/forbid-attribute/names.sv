// option: names clock keep_*
// An attribute is reported when its name is one listed or matches a pattern,
// in the case it is written; one of several in an instance alone.
module names (
  (* clock = "clk_i" *) input logic en_i,
  (* Clock *) input logic d_i,
  output logic q_o
);
  (* keep_hierarchy, dont_touch *) logic q;
  (* keep *) logic r;
  (* full_case *) logic s;
  assign q_o = d_i;
endmodule
