// Two assignments that give the same bits of a `wire` or a `tri` one constant
// are one driver: the first drives, and the graph says that the other is left
// out. Whatever else drives a net twice is there twice.
module top (
  input logic clk, rst_n, a,
  input logic [3:0] d,
  output logic [3:0] q,
  output wire tied,
  output wire [7:0] same, apart, wider, undefined,
  output tri both,
  output tri0 pulled,
  output wire copied
);
  // An initialiser, an operand of a concatenation and a part count alike.
  wire [3:0] low = 4'h5;
  localparam int unsigned Five = 5;
  assign {tied, low} = {1'b0, 4'(Five)};
  assign tied = 1'b0;
  assign tied = '0;
  assign same[3:0] = 4'h3;
  assign same[7:4] = low;
  assign same[3:0] = 4'b0011;
  assign both = 1'b1, both = 1'b1;

  // A register resets to it all the same.
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) q <= low;
    else q <= d;

  // Other values, other bits, a value not defined, a net that resolves in a
  // way of its own, and a value that is no constant.
  assign apart = 8'h01;
  assign apart = 8'h02;
  assign wider = 8'h00;
  assign wider[3:0] = 4'h0;
  assign undefined = 8'hxx;
  assign undefined = 8'hxx;
  assign pulled = 1'b1;
  assign pulled = 1'b1;
  assign copied = a;
  assign copied = a;
endmodule
