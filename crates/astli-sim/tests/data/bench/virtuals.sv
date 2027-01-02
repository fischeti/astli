// Handles of interfaces, and drivers that work through them.
interface stream_if #(parameter type T = logic [7:0]) (input logic clk_i);
  T data;
  logic valid;
  logic ready;
  modport Out (output data, valid, input ready, clk_i);
  modport In (input data, valid, clk_i, output ready);
endinterface

package drivers;
  class driver #(parameter type T = logic, parameter time TA = 0, parameter time TT = 0);
    virtual stream_if #(.T(T)) stream;
    int sent;
    function new(virtual stream_if #(.T(T)) stream);
      this.stream = stream;
    endfunction
    task cycle_start();
      #TT;
    endtask
    task cycle_end();
      @(posedge stream.clk_i);
    endtask
    task reset_out();
      stream.data <= '0;
      stream.valid <= 0;
    endtask
    task reset_in();
      stream.ready <= 0;
    endtask
    task send(input T data);
      stream.data <= #TA data;
      stream.valid <= #TA 1;
      cycle_start();
      while (stream.ready != 1) begin cycle_end(); cycle_start(); end
      cycle_end();
      stream.valid <= #TA 0;
      sent++;
    endtask
    task recv(output T data);
      stream.ready <= #TA 1;
      cycle_start();
      while (stream.valid != 1) begin cycle_end(); cycle_start(); end
      data = stream.data;
      cycle_end();
      stream.ready <= #TA 0;
    endtask
  endclass
endpackage

module register #(type T = logic) (input logic clk_i, input logic rst_ni, stream_if.In in, stream_if.Out out);
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) out.valid <= 0;
    else if (in.ready) begin
      out.valid <= in.valid;
      if (in.valid) out.data <= in.data;
    end
  assign in.ready = out.ready || !out.valid;
endmodule

module top;
  timeunit 1ns; timeprecision 1ps;
  typedef struct packed { logic [3:0] id; logic [7:0] data; } item_t;
  localparam time CP = 10ns;
  logic clk = 0, rst_n = 0;
  always #(CP/2) clk = !clk;
  stream_if #(.T(item_t)) in (.clk_i(clk));
  stream_if #(.T(item_t)) out (.clk_i(clk));
  register #(.T(item_t)) i_dut (.clk_i(clk), .rst_ni(rst_n), .in(in), .out(out));

  typedef drivers::driver #(.T(item_t), .TA(CP * 0.2), .TT(CP * 0.8)) driver_t;
  driver_t master = new(in);
  driver_t slave = new(out);
  item_t expected [$];
  int seen;
  virtual stream_if #(.T(item_t)) watched;

  initial begin
    master.reset_out();
    @(posedge rst_n);
    repeat (2) @(posedge clk);
    for (int i = 0; i < 10; i++) begin
      automatic item_t item = '{id: 4'(i), data: 8'(i * 37)};
      expected.push_back(item);
      master.send(item);
      if (i % 3 == 0) repeat (i) @(posedge clk);
    end
  end
  initial begin
    automatic item_t got;
    slave.reset_in();
    @(posedge rst_n);
    while (seen < 10) begin
      slave.recv(got);
      assert (got == expected.pop_front()) else $error("mismatch");
      $display("%0t got %0d %h", $time, got.id, got.data);
      seen++;
      if (seen % 4 == 0) repeat (3) @(posedge clk);
    end
    watched = in;
    $display("%0d %0d %b %b", master.sent, slave.sent, watched.valid, watched == master.stream);
    watched = null;
    $display("%b", watched == null);
    $finish;
  end
  initial begin #33 rst_n = 1; end
endmodule
