// What hardware is built of is reported, wherever it is written, and what
// only simulation runs or the parameters decide is not.
// synthesized: top

package util;
  function automatic logic valid(input logic [3:0] v);
    return $onehot0(v);  // in what calls it
  endfunction

  function automatic logic simulated(input logic [3:0] v);
    return $onehot0(v);
  endfunction
endpackage

module leaf #(
  parameter logic [3:0] Mask = 4'b0110,
  parameter bit Count = 1'b0
) (
  input  logic       clk_i,
  input  logic [3:0] d_i,
  output logic [2:0] n_o
);
  // Constants, evaluated before any hardware is built.
  localparam int unsigned Ones = $countones(Mask);
  if ($onehot(Mask)) begin : gen_one
    assign n_o = 3'($countones(d_i));  // in no instance
  end else if (Count) begin : gen_count
    always_ff @(posedge clk_i) n_o <= 3'($countones(d_i & Mask));  // once, though built twice
  end else begin : gen_none
    assign n_o = 3'($countones(Mask)) + 3'(Ones);
  end
endmodule

module top (
  input  logic       clk_i,
  input  logic [3:0] d_i,
  output logic       a_o,
  output logic       b_o,
  output logic [2:0] n_o,
  output logic [2:0] m_o,
  output logic [2:0] k_o
);
  assign a_o = $onehot(d_i);

  logic [3:0] seen_q;
  always_ff @(posedge clk_i) begin
    if ($onehot0(d_i)) seen_q <= d_i;
    $display("%d", $countones(d_i));
    assert ($onehot(d_i));
  end
  assign b_o = util::valid(seen_q);

  // Read by an assertion alone, and synthesized all the same.
  logic checked;
  assign checked = $onehot(seen_q);
  assert property (@(posedge clk_i) checked && $onehot0(seen_q));
  assert property (@(posedge clk_i) util::simulated(d_i));

  initial if ($countones(d_i) > 2) $display("many");

`define ONES(v) $countones(v)
  leaf #(.Count(1'b1)) u_a (.clk_i, .d_i(4'(`ONES(d_i))), .n_o(n_o));
  leaf #(.Count(1'b1), .Mask(4'b1010)) u_b (.clk_i, .d_i, .n_o(m_o));
  leaf u_c (.clk_i, .d_i, .n_o(k_o));
endmodule
