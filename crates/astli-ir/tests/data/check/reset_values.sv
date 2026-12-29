// An asynchronous reset to an input is one to a constant where every instance
// gives the input the same one, through any number of modules and nets, and
// each element of an array.
module top (
  input logic clk, rst_n,
  input logic [7:0] d, boot,
  output logic [7:0] same[4], other[2], outer, looped, apart
);
  localparam BOOT = 'h1000;
  wire [31:0] address = BOOT;
  middle u_first (.clk, .rst_n, .boot(BOOT), .d, .q(same[0]));
  middle u_second (.clk, .rst_n, .boot(address), .d, .q(same[1]));
  row #(.W(8)) u_row[2] (.clk, .rst_n, .boot({2{8'h21}}), .d, .q(same[2:3]));

  // Each is reset to something else, or to what no instance knows.
  row #(.W(4)) u_apart[2] (.clk, .rst_n, .boot(8'h21), .d(d[3:0]), .q(apart));
  leaf_of_two u_one (.clk, .rst_n, .boot(8'h1), .d, .q(other[0]));
  leaf_of_two u_two (.clk, .rst_n, .boot(8'h2), .d, .q(other[1]));
  leaf_of_input u_input (.clk, .rst_n, .boot, .d, .q(outer));
  // It is reset at the wrong level.
  always_ff @(posedge clk or negedge rst_n)
    if (rst_n) looped <= '0;
    else looped <= d;
endmodule

module middle (
  input logic clk, rst_n,
  input logic [31:0] boot,
  input logic [7:0] d,
  output logic [7:0] q
);
  leaf u_leaf (.clk, .rst_n, .boot(boot[15:0]), .d, .q);
endmodule

module leaf (
  input logic clk, rst_n,
  input logic [15:0] boot,
  input logic [7:0] d,
  output logic [7:0] q
);
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) q <= boot[15:8] + 8'd1;
    else q <= d;
endmodule

module row #(parameter int W = 1) (
  input logic clk, rst_n,
  input logic [W-1:0] boot, d,
  output logic [W-1:0] q
);
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) q <= boot;
    else q <= d;
endmodule

module leaf_of_two (
  input logic clk, rst_n,
  input logic [7:0] boot, d,
  output logic [7:0] q
);
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) q <= boot;
    else q <= d;
endmodule

module leaf_of_input (
  input logic clk, rst_n,
  input logic [7:0] boot, d,
  output logic [7:0] q
);
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) q <= boot;
    else q <= d;
endmodule
