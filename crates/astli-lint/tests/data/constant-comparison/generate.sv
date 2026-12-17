// An index that names a genvar, a loop's variable or a parameter is the
// same only by those names: `m` and `0` are equal in one iteration, and
// `N-1` and `3` at one instance's values, but each differs in another. A
// constant of literals alone is the same by its value.
module top #(parameter int N = 4) (
  input  logic [N-1:0][3:0]   key_i,
  output logic [N-1:0]        agree_o,
  output logic [N-1:0]        self_o,
  output logic [N-1:0][N-1:0] above_o,
  output logic [4:0]          y
);
  for (genvar m = 0; m < N; m++) begin : g_m
    assign agree_o[m] = key_i[m] == key_i[0];
    assign self_o[m] = key_i[m] == key_i[m];
    for (genvar c = 0; c < N; c++) begin : g_c
      assign above_o[m][c] = key_i[m] > key_i[c];
    end
  end

  always_comb begin
    for (int i = 0; i < 2; i++) y[i] = key_i[i] != key_i[1];
    y[2] = key_i[N-1] == key_i[3];
    y[3] = key_i[N-1] == key_i[N-1];
    y[4] = key_i[2-1] == key_i[1];
  end
endmodule
