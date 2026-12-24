// What no synthesis tool builds, each named where it stands.
module top (
  input logic clk, rst_n, a,
  input logic [7:0] d,
  output logic [7:0] popped, halved, notified, both, drawn, listed, forked, forced, paused, held
);
  logic [7:0] fifo[$];
  logic [7:0] many[];
  logic [7:0] table_of[string];
  string name;
  event go;
  bit ticking;

  class item;
    logic [7:0] id;
  endclass
  item last;

  // One mistake a process, at the first of what stops it.
  always_ff @(posedge clk) if (a) fifo.push_back(d);
  always_ff @(posedge clk) popped <= fifo[0];
  always_ff @(posedge clk) many[0] <= d;
  always_ff @(posedge clk) table_of["a"] <= d;
  always_ff @(posedge clk) last.id <= d;
  always_ff @(posedge clk) begin
    real half;
    half = d / 2.0;
    halved <= 8'(int'(half));
  end
  always @(posedge clk) begin
    name = "a";
    $display("%s", name);
  end
  always @(posedge clk) -> go;
  always @(go) notified = d;

  // Neither edge is one of a reset, in either order.
  always_ff @(posedge clk or negedge rst_n) both <= d;
  // Told is what stops it, not that `rst_n` is no clock.
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) drawn <= '0;
    else drawn <= 8'($urandom);
  always_ff @(negedge rst_n or posedge clk)
    if (!rst_n) listed <= '0;
    else listed <= 8'($urandom);

  always @(posedge clk) fork
    forked <= d;
  join
  always @(a) force forced = d;
  always @(posedge clk) wait (a) paused <= d;
  always #5 ticking = ~ticking;
  // Where the call stands is not where it stops.
  function automatic logic [7:0] now();
    return 8'($time);
  endfunction
  assign held = now();
endmodule
