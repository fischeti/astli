`timescale 1ns/1ns
// Signals of an interface, and of blocks that are generated.
interface stream_if (input logic clk);
  logic valid, ready;
  logic [7:0] data;
  modport source (output valid, output data, input ready, input clk);
  modport sink (input valid, input data, output ready, input clk);
endinterface

module source (stream_if.source out);
  initial begin
    out.valid = 0;
    for (int i = 1; i <= 4; i++) begin
      @(posedge out.clk);
      out.valid <= 1;
      out.data <= 8'(i * 3);
      do @(posedge out.clk); while (!out.ready);
      out.valid <= 0;
    end
  end
endmodule

module sink (stream_if.sink in);
  logic [1:0] count = 0;
  always_ff @(posedge in.clk) count <= count + 1;
  assign in.ready = count[1];
endmodule

module top;
  logic clk = 0;
  always #5 clk = ~clk;
  stream_if bus (.clk);
  source i_source (.out(bus));
  sink i_sink (.in(bus));

  logic [1:0] done = 0;
  always @(posedge clk) if (bus.valid && bus.ready) $display("%0t %0d", $time, bus.data);

  for (genvar g = 0; g < 2; g++) begin : gen_wait
    logic [3:0] seen = 0;
    always @(posedge clk) if (bus.valid) seen <= seen + 4'(g + 1);
    initial begin
      wait (seen > 5);
      $display("%0t %0d seen %0d", $time, g, seen);
      done[g] = 1;
    end
  end

  initial begin
    wait (&done);
    #40 $display("%0t %0d %0d", $time, gen_wait[0].seen, gen_wait[1].seen);
    $finish;
  end
endmodule
