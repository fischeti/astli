// What an assertion runs, or `wait_order`, is a statement that may be left out
// before `else`. The empty statement `;` is one, and ends it: the `else` after
// `assert (x);` is the `if`'s around it (1800-2023, 16.3), as it is after
// `assert property (p);`, `expect (p);` and `wait_order (a, b);`. One after a
// statement that runs something, or after none, is the assertion's.
module m;
  always_ff @(posedge clk) begin
    if (s) assert (x); else foo();
    if (s) assume (x); else foo();
    if (s) assert #0 (x); else foo();
    if (s) assert property (p); else foo();
    if (s) assert property (p) bar(); else foo();
    if (s) assert property (p) else foo();
    if (s) assert (x) bar(); else foo();
    if (s) assert (x) else foo();
    if (s) if (t) assert (x); else foo(); else bar();
    if (s) expect (p); else foo();
    if (s) wait_order (a, b); else foo();
    if (s) wait_order (a, b) bar(); else foo();
    if (s) wait_order (a, b) else foo();
  end
endmodule
