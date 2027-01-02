`timescale 1ns/1ps
// What a testbench sees of the hardware, and the hardware of it.
module counter #(
  parameter int Width = 8
) (
  input  logic             clk_i,
  input  logic             rst_ni,
  input  logic             en_i,
  input  logic [Width-1:0] by_i,
  output logic [Width-1:0] count_o,
  output logic             wraps_o
);
  logic [Width:0] next;
  int unsigned steps;
  logic [7:0] changes = 8'd100;

  assign next = count_o + by_i;
  assign wraps_o = en_i & next[Width];

  always_ff @(posedge clk_i or negedge rst_ni) begin
    if (!rst_ni) count_o <= '0;
    else if (en_i) count_o <= next[Width-1:0];
  end

  always_ff @(posedge clk_i) if (en_i) begin
    steps++;
    changes <= changes + 1;
  end

  // Hardware that only a testbench looks at.
  always @(posedge wraps_o) $display("%0t %m wraps at %0d", $time, count_o);
endmodule

module top;
  logic clk, rst_n, en;
  logic [7:0] by, count;
  logic wraps, gated;
  logic [3:0] half = 0;

  initial begin
    clk = 0;
    forever #5 clk = ~clk;
  end

  counter i_counter (
    .clk_i(clk), .rst_ni(rst_n), .en_i(en), .by_i(by), .count_o(count), .wraps_o(wraps)
  );

  assign gated = clk & en;
  // A register of the same clock as one that a process drives.
  always_ff @(posedge gated) half <= half + 1;

  initial begin
    rst_n = 1; en = 0; by = 0;
    #1 rst_n = 0;
    #1 $display("%0t reset %0d", $time, count);
    #1 rst_n = 1;
    @(negedge clk);
    en = 1; by = 100;
    #1 $display("%0t count %0d wraps %b", $time, count, wraps);
    repeat (5) begin
      @(posedge clk);
      // What the register held until the edge.
      $display("%0t count %0d wraps %b half %0d", $time, count, wraps, half);
      by <= by + 1;
    end
    @(negedge clk) en = 0;
    by <= #2 7;
    @(by) $display("%0t by %0d", $time, by);
    repeat (2) @(posedge clk);
    #1 $display("%0t count %0d half %0d", $time, count, half);
    $display("steps %0d changes %0d", i_counter.steps, i_counter.changes);
    $finish;
  end
endmodule
