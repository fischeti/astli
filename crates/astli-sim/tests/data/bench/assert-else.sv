`timescale 1ns/1ns
// The `else` after an assertion that runs nothing, `assert (x);`, is the
// `if`'s: it runs where the condition of the `if` does not hold, and not
// where the assertion fails. With a statement, or none, before it, it is the
// assertion's, which these do not reach, as they hold.
module top;
  logic on = 0;
  logic ok = 1;
  initial begin
    if (on) assert (ok); else $display("if: not on");
    if (on) begin assert (ok); end else $display("if: not on either");
    if (on) assert (ok) $display("no"); else $display("no");
    on = 1;
    if (on) assert (ok); else $display("no: the if holds");
    if (on) assert (ok) else $display("no: the assertion holds");
    $finish;
  end
endmodule
