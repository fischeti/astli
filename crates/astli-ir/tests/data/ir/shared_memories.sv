// Memories that several processes write at one edge: one register, in which
// the process written later counts where two write one row.
module top (
  input logic clk, we, other,
  input logic [1:0] be,
  input logic [1:0] a, b, c,
  input logic [7:0] x, y,
  output logic [7:0] two_o, bytes_o, fixed_o, both_o, swap_o, ports_o, counted
);
  logic [7:0] two[4], fixed[4], both[4], two_more[4], swap[4], ports[4];
  logic [1:0][3:0] bytes[4];

  always @(posedge clk) if (we) two[a] <= x;
  always @(posedge clk) if (other) two[b] <= y;
  assign two_o = two[c];

  always @(posedge clk) if (be[0]) bytes[a][0] <= x[3:0];
  always @(posedge clk) if (be[1]) bytes[b][1] <= y[3:0];
  always @(posedge clk) if (we) bytes[c] <= x;
  assign bytes_o = bytes[b];

  // A row that is known in one of them, and in two; the last row is a
  // register of its own.
  always @(posedge clk) if (we) fixed[0] <= x;
  always @(posedge clk) if (other) fixed[0] <= y;
  always @(posedge clk) if (be[0]) fixed[{1'b0, a[0]}] <= ~x;
  always @(posedge clk) fixed[3] <= y;
  assign fixed_o = fixed[c];

  // One that writes something else too, in each of its branches.
  always @(posedge clk) begin
    counted <= counted ^ x;
    if (we) both[a] <= counted;
    else two_more[a] <= counted;
  end
  always @(posedge clk)
    if (other) begin
      both[b] <= y;
      two_more[b] <= x;
    end
  assign both_o = both[c] ^ two_more[c];

  // Each reads what a row held before any of them wrote.
  always @(posedge clk) if (we) swap[a] <= swap[b] ^ x;
  always @(posedge clk) if (other) swap[b] <= swap[a];
  assign swap_o = swap[c];

  // A port for each turn: all of one counts before all of the next.
  for (genvar i = 0; i < 2; i++) begin : gen_port
    always @(posedge clk) if (be[i]) ports[a + 2'(i)] <= x;
    always @(posedge clk) if (we) ports[b ^ 2'(i)] <= y;
  end
  // Written after both.
  always @(posedge clk) if (other) ports[c] <= x ^ y;
  assign ports_o = ports[c];
endmodule
