// A parameter combined into a condition by `&&` or `||` is the
// configuration's choice, whatever its value: `Enable && en_i` is an
// enable on `en_i`, and `(Debug && dbg_i) ? a : b` a mux on `dbg_i`. Past
// the parameters, logic is logic.
module conditions #(
  parameter bit Enable = 1'b0,
  parameter bit Debug  = 1'b0
) (
  input  logic       clk_i,
  input  logic       en_i,
  input  logic       dbg_i,
  input  logic       err_i,
  input  logic [3:0] a_i,
  input  logic [3:0] b_i
);
  logic [3:0] a_q, b_q, c_q, d_q;

  always_ff @(posedge clk_i) begin
    if (Enable && en_i) a_q <= a_i;
    if (!Enable || en_i) b_q <= b_i;
    if (Enable && en_i && !err_i) c_q <= a_i;
    d_q <= (Debug && dbg_i) ? a_i : b_i;
  end
endmodule
