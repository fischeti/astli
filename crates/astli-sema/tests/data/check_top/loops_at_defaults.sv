// What no top builds is checked at its parameters' defaults, but a loop
// there is not followed past 8,192 blocks, nor are more built in one
// module: a default may be no value to build with, as `"inv"`, 6,909,558 as
// a number, is not. What a top builds is, at its defaults or not.
typedef enum logic {A, B} e_t;

module built #(parameter int N = 9000) ();
  for (genvar i = 0; i < N; i++) begin : g_long
    e_t x;
    assign x = 1'b1;
  end
endmodule

module unused ();
  for (genvar i = 0; i < 9000; i++) begin : g_long
    e_t x;
    assign x = 1'b1;
  end
  for (genvar i = 0; i < 100; i++) begin : g_short
    e_t y;
    assign y = 1'b1;
  end
endmodule

module unset #(parameter N = "inv", localparam int L = $clog2(N)) ();
  for (genvar i = 0; i < L; i++) begin : g_level
    for (genvar j = 0; j < N / 2 ** (i + 1); j++) begin : g_node
      logic q;
    end
  end
  e_t z;
  assign z = 1'b1;
endmodule

module top;
  built u_built ();
endmodule
