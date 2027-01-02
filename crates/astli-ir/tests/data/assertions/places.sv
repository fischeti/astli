// Where an assertion stands: an interface's is part of the module, and a
// generate block's is told by its place. A `default clocking` is no clock
// that is read, and the assertion says so.
interface bus_if (input logic clk);
  logic valid, ready;
  assert property (@(posedge clk) valid |=> ready);
endinterface

module top (input logic clk, input logic a);
  bus_if bus (.clk);
  default clocking cb @(posedge clk); endclocking
  assert property (a);
  if (1) begin : g_on
    for (genvar i = 0; i < 2; i++) begin : g_lane
      assert property (@(posedge clk) a);
    end
  end
endmodule
