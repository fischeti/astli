// What is not reported: a select in range, one whose index sema cannot
// evaluate, one guarded by a constant condition that never evaluates it,
// a constant array's, which `check` reports, a class's, and one built at a
// placeholder width.
module t #(parameter int N = 4) (input logic [N-1:0] v, input logic [1:0] i);
  localparam logic [7:0] Table [2] = '{8'd1, 8'd2};
  logic [7:0] x, y, z, t;
  logic [7:0] w;
  logic r;
  assign r = v[N-1];
  assign r = v[i];
  assign w = Table[2];
  for (genvar I = 0; I < 8; I++) begin : gen_guarded
    assign x[I] = I < N ? v[I] : 1'b0;
    assign y[I] = (I < N) && v[I];
    always_comb begin
      if (I < N) z[I] = v[I];
      else z[I] = 1'b0;
    end
    if (I < N) begin : gen_in
      assign t[I] = v[I];
    end
  end
  class c;
    logic [3:0] f;
    function logic g();
      return f[4];
    endfunction
  endclass
endmodule

// A width left at 0, a placeholder every instance overrides, builds no
// design: `[W-1:0]` is `[-1:0]`, and `W-1` of an unsigned `W` wraps.
module placeholder #(parameter int unsigned W = 0) (
  input logic [W-1:0] v,
  output logic [1:0] y
);
  assign y = v[1:0];
  assign y[0] = v[W-1];
endmodule
