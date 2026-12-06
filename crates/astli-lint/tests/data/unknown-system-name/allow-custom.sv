// option: allow $acme_log $pli_*
// A name set replaces the default: a name spelled out matches only itself,
// and one with a `*` needs at least a character where the `*` is.
module allow_custom;
  initial begin
    $acme_log("x");
    $acme_logs("x");
    $acme_lo("x");
    $pli_init;
    $pli_;
    $fsdbDumpvars(0, allow_custom);
  end
endmodule
