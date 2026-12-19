// The type each operand takes from the expression around it and from what
// the whole is given to, and its value there. `a` and `b` are 16 bits in
// `wide = a * b + 16'd3`, as the sum is; a carry is kept where the target
// holds it and lost where it does not; a comparison's operands meet at the
// wider of the two, a shift's amount and a concatenation's parts stand by
// themselves, and a condition decides between arms at the type of both.
module top;
  logic [7:0] a, b, n;
  logic [15:0] wide;
  logic [3:0] sel;
  logic flag;
  logic signed [7:0] s;
  logic signed [15:0] sw;

  localparam logic [8:0] Carry = 8'hff + 8'h01;
  localparam logic [7:0] Lost = 8'hff + 8'h01;
  localparam int unsigned Shifted = 4'b1 << 3'd4;
  localparam logic [7:0] Unsigned = 4'sd15 + 4'd1;
  localparam logic [15:0] Extended = -4'sd1;
  localparam logic Compared = 4'hf == 8'h0f;
  localparam logic [7:0] Chosen = 1'b1 ? 4'hf : 8'h01;
  localparam logic [11:0] Joined = {4'ha, 4'hb} + 1'b1;

  assign wide = a * b + 16'd3;
  assign flag = a < wide;
  assign n = sel << 2'd1;
  assign sw = s + 8'sd1;
  assign n = flag ? a : sel;
  assign wide = {a, b} & ~sel;
  assign flag = sel inside {[4'd1 : 4'd3], 8'hff};
  assign n = signed'(sel) + s;
  assign wide = 4'(a) + b;

  function automatic logic [15:0] widen(logic [15:0] x);
    return x;
  endfunction
  assign wide = widen(a + 8'd1);

  always_comb begin
    n = 0;
    n += sel;
    n <<= 2'd2;
  end
endmodule
