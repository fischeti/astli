// What a synthesis tool may build and astli does not lower: no judgement of
// the code.
module top (
  input logic clk, clk_b, rst_n, a, b,
  input logic [7:0] d,
  input logic [2:0] n,
  output logic [7:0] ended, picked, loaded, waited, twice, gated, risen, beside, cleared,
  output logic gate, either, inverted, again, bit_of,
  output wire pad
);
  logic [7:0] ports[8];
  logic outside;

  and u_and (gate, a, b);
  // One without a name is there all the same.
  or (either, a, b);
  inverter u_inverter (inverted, a);
  inverter (again, a);
  assign pad = a ? b : 1'bz;
  assign bit_of = u_leaf.inner;
  assign outside = a;
  always_comb begin
    ended = '0;
    for (int i = 0; i < d + n; i++) ended ^= d >> i;
  end
  always_comb picked[n] = a;
  always_ff @(posedge clk) if (a) ports[n] <= d;
  always_ff @(posedge clk_b) if (b) ports[n] <= ~d;
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) loaded <= d;
    else loaded <= ~d;
  // Data at the reset's edge too: the wrong level is tested, or a register
  // stands beside the `if` that tests it.
  always_ff @(posedge clk or negedge rst_n)
    if (rst_n) risen <= '0;
    else risen <= d;
  always_ff @(posedge clk or negedge rst_n) begin
    beside <= d;
    if (!rst_n) cleared <= '0;
    else cleared <= d;
  end
  always @(posedge clk) begin
    @(posedge clk);
    waited <= d;
  end
  always_ff @(edge clk) twice <= d;
  always_ff @(posedge clk iff a) gated <= d;
  leaf #(.W(1)) u_leaf (.a(outside));
  // The same place, built with other parameters, is told once.
  leaf #(.W(2)) u_wide (.a({a, b}));
endmodule

primitive inverter (output y, input a);
  table 0 : 1; 1 : 0; endtable
endprimitive

module leaf #(parameter int W = 1) (input logic [W-1:0] a);
  logic inner;
  assign inner = ^a;
  logic [3:0] kept;
  always_comb begin
    logic [3:0] t;
    if (inner) t = '1;
    kept = t;
  end
endmodule
