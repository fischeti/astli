// A real rounded where it is given to something integral: an assignment, a
// compound one, an initialiser, a parameter's value and an override, a
// connection to an input and from an output, an argument and a `return`.
module sub #(parameter int P = 1) (
  input  logic [7:0] a_i,
  output real        r_o
);
  assign r_o = 0.5;
endmodule

module top (output logic [7:0] y_o);
  real r = 2.5;
  shortreal s = 1.25;
  realtime t = 1.5;
  logic [7:0] n = r;
  logic [7:0] m, k;
  localparam int P = 2.7;

  function automatic int half(int value);
    return value / 2.0;
  endfunction

  assign y_o = r;
  always_comb begin
    m = s;
    m += t;
    k = half(r);
  end
  sub #(.P(3.5)) u_sub (.a_i(r * 2), .r_o(n));
endmodule
