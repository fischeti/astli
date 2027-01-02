// A concurrent assertion's property is typed beside what the frame
// evaluates: its forms, and the boolean expressions in them, each by
// itself. A sampled value function is a call read as one, with how many
// cycles it looks back and its gate. What is not read stands as
// unsupported, at its place: a property a design declares, `until`, a
// repetition, a bound that is no constant or is negative, `.triggered`,
// `.matched` and `.ended`, an implication or `not` where a sequence
// stands, and a call that has an event argument or a number of cycles
// below 1; an empty number of cycles is 1 (16.9.3).
module top #(parameter int N = 2, parameter int M = -1) (
  input logic clk, rst, en, incr_valid,
  input logic [3:0] value, value_next,
  input int n
);
  property p_any (x);
    x;
  endproperty
  sequence s1;
    en ##1 incr_valid;
  endsequence

  a_inc: assert property (@(posedge clk) disable iff (rst)
    incr_valid |=> $past(value_next) == value);
  assert property (@(posedge clk) $rose(en) |-> ##[1:3] $stable(value));
  assert property (@(posedge clk) $fell(en) ##N $changed(value));
  cover property (@(posedge clk) ##[*] en and not incr_valid or ##[+] rst);
  assert property (@(posedge clk) $past(value, N, en) == value);
  assert property (@(posedge clk) $past($past(value)) == value);
  assert property (@(posedge clk) $past(value + $past(value_next), 2) == value);
  assert property (@(posedge clk) $stable(value) || !en);
  assert property (@(posedge clk) incr_valid |-> @(negedge clk) en);
  assert property (@(posedge clk) en |-> ##[1:$] incr_valid);
  assume property (@(posedge clk) p_any(en));
  assert property (@(posedge clk) en until incr_valid);
  assert property (@(posedge clk) en [*2] |-> incr_valid);
  assert property (@(posedge clk) en |-> ##[1:n] incr_valid);
  assert property (@(posedge clk) $past(value, 1, , @(posedge clk)) == value);
  assert property (@(posedge clk) $rose(en, @(posedge clk)));
  assert property (@(posedge clk) $past(value, 0) == value);
  assert property (@(posedge clk) $past(value, n) == value);
  assert property (@(posedge clk) $past(value, -1) == value);
  assert property (@(posedge clk) en ##M incr_valid);
  assert property (@(posedge clk) $past(value, , en) == value);
  assert property (@(posedge clk) s1.triggered |-> en);
  assert property (@(posedge clk) s1.matched);
  assert property (@(posedge clk) s1.ended);
  assert property (@(posedge clk) not en |-> incr_valid);
  assert property (@(posedge clk) en ##1 @(posedge clk) incr_valid |-> rst);
  assert property (@(posedge clk) en ##1 (incr_valid |-> rst));
  for (genvar i = 0; i < 2; i++) begin : g
    assert property (@(posedge clk) $past(value[i]) == value[i + 1]);
  end
endmodule
