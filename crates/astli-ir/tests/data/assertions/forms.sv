// What a module's concurrent assertions come out as: their clock, reset,
// sampled value functions with the values their variables are declared with,
// the forms of a property, and what is not read with its reason. One that is
// in a generate loop is one for each iteration, told apart by its place.
module top #(parameter int N = 2, parameter int M = -1) (
  input logic clk, rst, en, incr_valid,
  input logic [3:0] value, value_next,
  input logic [7:0] wide,
  input int n
);
  logic [3:0] count = 4'd5;
  logic seen = 1'b1;
  logic plain;
  property p_any (x);
    x;
  endproperty

  default disable iff (rst);

  a_inc: assert property (@(posedge clk) incr_valid |=> $past(value_next) == value)
    else $error("count");
  assert property (@(posedge clk) disable iff (1'b0) $rose(en) |-> ##[1:3] $stable(value));
  assume property (@(negedge clk) $fell(en) ##N $changed(value));
  c_gate: cover property (@(posedge clk) $past(count, 2, en) == value);
  assert property (@(posedge clk) $past($past(seen)) |-> plain);
  assert property (@(posedge clk) en |-> @(negedge clk) incr_valid);
  assert property (@(posedge clk) en |-> ##[1:$] incr_valid);
  assert property (@(posedge clk) 4'($past(wide)) == value);
  assert property (@(posedge clk) a_wide(value) == 1);
  assert property (@(posedge clk) p_any(en));
  assert property (@(posedge clk) en until incr_valid);
  assert property (@(posedge clk) $past(value, 1, , @(posedge clk)) == value);
  assert property (@(posedge clk) $past(value, -1) == value);
  assert property (@(posedge clk) en ##M incr_valid);
  assert property (en |-> incr_valid);
  assert property (@(posedge clk or negedge rst) en);
  assert property (@(posedge clk) (en ##1 incr_valid) |-> not rst);

  for (genvar i = 0; i < 2; i++) begin : g
    a_bit: assert property (@(posedge clk) $past(value[i]) == value[i + 1]);
  end

  always @(posedge clk) begin
    assert property ($stable(en));
    if (en) assert property (incr_valid);
  end

  function automatic logic [3:0] a_wide (input logic [3:0] v);
    return v;
  endfunction
endmodule
