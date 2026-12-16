// option: names *ASSERT* *ASSUME*
// option: allow PRJ_* ASSUME_OK
// A use whose name `allow` matches is not reported, though `names` matches
// it too: the project's own assertion macros beside every other library's.
module exempt (
  input logic clk_i,
  input logic a_i
);
  `ASSERT(a_high, a_i)
  `DV_ASSERT_KNOWN(a_known, a_i)
  `PRJ_ASSERT(a_mine, a_i)
  `PRJ_STATIC_ASSERT(1)
  `ASSUME(a_assumed, a_i)
  `ASSUME_OK(a_ok, a_i)
  `PRJ_CHECK(a_i)
endmodule
