// What synthesis ignores is no error: a design may hold it and be hardware.
// Nor is what the parameters leave out.
module top #(
  parameter bit Trace = 0,
  parameter string Name = "top"
) (
  input logic clk, rst_n,
  input logic [7:0] d,
  output logic [7:0] q, r
);
  localparam real Half = 0.5;
  localparam int Turns = int'(8 * Half);
  int file;
  string line;
  logic [7:0] queue[$];

  initial begin
    file = $fopen("log");
    #10 queue.push_back(8'd1);
    fork
      wait (rst_n);
    join
  end
  final $fclose(file);

  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) q <= '0;
    else begin
      q <= #1 d;
      $display("%t %s", $time, Name);
      if (Trace) line = $sformatf("%0d", d);
    end
  // It writes nothing, so it is a register of neither edge.
  always @(posedge clk or negedge rst_n) $display("%0d", d);
  always_comb begin
    r = Name == "top" ? d : '0;
    for (int i = 0; i < Turns; i++) r[i] = ~r[i];
    case (Name)
      "bottom": r[7] = 0;
      "top", "side": r[7] = d[0];
      default: ;
    endcase
  end
  assert property (@(posedge clk) d != 0);
  if (Trace) begin : gen_trace
    always @(posedge clk) queue.push_back(d);
  end
endmodule
