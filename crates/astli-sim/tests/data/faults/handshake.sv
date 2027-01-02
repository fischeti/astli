// A fault may also keep the test from ever ending, or the design from
// settling. What the testbench runs itself has none.
module top;
  logic clk = 0, valid = 0, ready;
  logic mode = 1, a, b;

  slow i_slow (.*);
  looped i_looped (.mode, .a, .b);

  always #1 clk = !clk;

  initial begin
    @(negedge clk) valid = 1;
    wait (ready);
    @(negedge clk) valid = 0;
    if (!b) $error("b is %b", b);
    mode = 0;
    #1 $finish;
  end
endmodule

module slow (input logic clk, valid, output logic ready);
  typedef enum logic [1:0] {Idle, Wait, Done} state_e;
  state_e state = Idle;
  assign ready = state == Done;
  always_ff @(posedge clk) begin
    case (state)
      Idle: if (valid) state <= Wait;
      Wait: state <= Done;
      Done: state <= Idle;
      default: state <= Idle;
    endcase
  end
  always_ff @(posedge clk) if (state == Done && valid) $display("done");
endmodule

module looped (input logic mode, output logic a, b);
  assign a = mode ? ~b : 1'b0;
  assign b = mode ? 1'b1 : a;
endmodule
