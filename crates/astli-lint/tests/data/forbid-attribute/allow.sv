// option: names *
// The waiver attribute is never reported, even where a pattern matches it:
// forbidding it would forbid waiving.
module allow;
  (* astli_allow = "forbid-reg" *) logic a;
  (* keep *) logic b;
endmodule
