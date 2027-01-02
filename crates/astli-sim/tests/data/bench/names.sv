`timescale 1ns/1ns
// Signals of an instance by their names from above.
module memory (
  input  logic       clk_i,
  input  logic [1:0] address_i,
  output logic [7:0] data_o
);
  logic [7:0] rows[4];
  always_ff @(posedge clk_i) rows[3] <= rows[3] + 1;
  assign data_o = rows[address_i];
endmodule

module lane (
  input  logic       clk_i,
  input  logic [1:0] address_i,
  output logic [7:0] data_o
);
  memory i_memory (.*);
  if (1) begin : gen_count
    logic [3:0] count = 0;
    always_ff @(posedge clk_i) count <= count + 1;
  end
endmodule

module top;
  logic clk = 0;
  logic [1:0] address = 0;
  logic [7:0] data[2];
  logic [3:0] counts;
  logic odd;

  for (genvar g = 0; g < 2; g++) begin : gen_lane
    lane i_lane (.clk_i(clk), .address_i(address), .data_o(data[g]));
  end

  always #5 clk = ~clk;
  // Hardware but for the name.
  assign counts = gen_lane[1].i_lane.gen_count.count + 1;
  wire last = gen_lane[0].i_lane.i_memory.rows[3][0];
  assign odd = last;

  initial begin
    for (int i = 0; i < 4; i++) begin
      gen_lane[0].i_lane.i_memory.rows[i] = 8'(i * 16);
      gen_lane[1].i_lane.i_memory.rows[i] = 8'(i);
    end
    for (int i = 0; i < 4; i++) begin
      #1 address = 2'(i);
      #0 $display("%0t %h %h", $time, data[0], data[1]);
    end
    repeat (3) begin
      @(negedge clk);
      $display("%0t %h %h %0d %b", $time, data[0], gen_lane[1].i_lane.data_o, counts, odd);
    end
    @(gen_lane[1].i_lane.gen_count.count);
    $display("%0t", $time);
    $finish;
  end
endmodule
