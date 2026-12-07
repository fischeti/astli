// An `always` that waits again inside is a testbench's process, not logic,
// and sets up with `=` what it drives with `<=` after each edge. A delay on
// a non-blocking assignment is no wait.
module waits (
  input logic clk_i,
  input logic en_i
);
  logic valid, ready, done, d;

  always begin
    valid = 1'b0;
    forever begin
      @(posedge clk_i);
      valid <= 1'b1;
    end
  end

  always @(posedge clk_i) begin
    ready = 1'b0;
    wait (en_i);
    ready <= 1'b1;
  end

  always @(posedge clk_i) begin
    done = 1'b0;
    #1 done <= 1'b1;
  end

  always @(posedge clk_i) begin
    d = 1'b0;
    d <= #1 1'b1;
  end
endmodule
