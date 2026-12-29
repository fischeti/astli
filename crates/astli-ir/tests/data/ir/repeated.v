module top (
  input wire clk,
  input wire rst_n,
  input wire a,
  input wire [3:0] d,
  output wire [3:0] q,
  output wire tied,
  output wire [7:0] same,
  output wire [7:0] apart,
  output wire [7:0] wider,
  output wire [7:0] undefined,
  output tri both,
  output tri0 pulled,
  output wire copied
);
  wire [3:0] low;
  assign low = 4'h5;
  assign tied = 1'h0;
  assign same[3:0] = 4'h3;
  assign same[7:4] = low;
  assign both = 1'h1;
  reg [3:0] r10;
  always @(posedge clk or negedge rst_n)
    if (!rst_n) r10 <= 4'h5;
    else r10 <= d;
  assign q = r10;
  assign apart = 8'h1;
  assign apart = 8'h2;
  assign wider = 8'h0;
  assign wider[3:0] = 4'h0;
  assign undefined = 8'bx;
  assign undefined = 8'bx;
  assign pulled = 1'h1;
  assign pulled = 1'h1;
  assign copied = a;
  assign copied = a;
endmodule
