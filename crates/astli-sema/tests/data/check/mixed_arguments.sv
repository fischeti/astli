// An instance connects its ports, and overrides its parameters, all by
// position or all by name, `.*` among those by name; a call gives its
// arguments by position first.
module sub #(parameter int A = 1, parameter int B = 2) (input logic a, input logic b);
endmodule

module m;
  logic x, y, a, b;
  sub u_named_first (.a(x), y);
  sub u_positional_first (x, .b(y));
  sub u_wildcard (x, .*);
  sub u_implicit (.a, .*);
  sub u_empty (x, );
  sub #(1, .B(2)) u_overrides (.a(x), .b(y));
  sub #(.A(1), .B(2)) u_by_name (x, y);
  // A position left empty, as a trailing comma leaves, is neither kind.
  sub #(.A(1), ) u_trailing (.a(x), .b(y), );

  function automatic int f(int a, int b = 1);
    return a + b;
  endfunction
  int r;
  initial begin
    r = f(.b(1), 2);
    r = f(1, .b(2));
    r = f(.a(1), .b(2));
    r = f(.a(1), );
    $display(.a(1), 2);
  end
endmodule

// In a generate construct, which may never be built, a warning.
module generated #(parameter bit Fast = 0);
  logic x, y;
  if (Fast) begin : gen_fast
    sub u_sub (.a(x), y);
  end
endmodule
