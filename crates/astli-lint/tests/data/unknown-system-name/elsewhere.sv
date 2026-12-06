// `$psprintf` and `$srandom` are `invalid-system-task-function`'s to report,
// not this rule's.
module elsewhere;
  string s;
  initial begin
    s = $psprintf("x");
    $srandom(3);
  end
endmodule
