// A variable an always_comb, always_ff, continuous assignment or instance
// drives may have no other driver; two plain processes may share one.
module sub (output logic o);
  assign o = 1'b0;
endmodule

module m (input logic clk_i, output logic q_o);
  logic comb, ff, cont, inst, plain;
  always_comb comb = 1'b0;
  always_comb comb = 1'b1;
  always_ff @(posedge clk_i) ff <= 1'b0;
  initial ff = 1'b1;
  assign cont = 1'b0;
  always @* cont = 1'b1;
  sub u_sub (.o(inst));
  assign inst = 1'b1;
  always @(posedge clk_i) plain = 1'b0;
  initial plain = 1'b1;
  assign q_o = 1'b0;
  always_comb q_o = 1'b1;
endmodule

// A driver in a generate arm clashes with one outside it, which exists
// whenever it does.
module nested #(parameter bit Fast = 1'b1) ();
  logic out;
  assign out = 1'b0;
  if (Fast) begin : gen_fast
    assign out = 1'b1;
  end
endmodule

// A `uwire` is a net with one driver only: an assignment, an output or its
// own initialiser. Each bit has its own.
module single (input logic a, output uwire o);
  uwire first = a, twice, joined;
  uwire [3:0] parts;
  assign first = a;
  assign twice = 1'b0;
  assign twice = 1'b0;
  sub u_sub (.o(joined));
  assign joined = a;
  assign parts[1:0] = 2'b00, parts[3:2] = 2'b11;
  assign o = a, o = !a;
endmodule
