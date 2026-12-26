// Arrays that a clock writes at an index: each write is in what the register
// is given once, as a row or a part of one.
module top (
  input logic clk, rst_n, we, other,
  input logic [1:0] be,
  input logic [3:0] a, b,
  input logic [15:0] x, y,
  output logic [15:0] plain_o, twice_o, bytes_o, past_o, reset_o,
  output logic [7:0] member_o
);
  typedef struct packed {
    logic [7:0] tag;
    logic [7:0] data;
  } line_t;
  logic [15:0] plain[16];
  logic [15:0] twice[16];
  logic [1:0][7:0] bytes[16];
  // Not a power of two, from its highest index down.
  logic [15:0] past[11:1];
  logic [15:0] reset[4];
  line_t lines[4];

  always_ff @(posedge clk) if (we) plain[a] <= x;
  assign plain_o = plain[b];

  // The later of two writes wins, also where the first is to a row known.
  always_ff @(posedge clk) begin
    if (we) twice[3] <= x;
    if (other) twice[a] <= x;
    else if (we) twice[b] <= y;
  end
  assign twice_o = twice[b];

  always_ff @(posedge clk)
    for (int i = 0; i < 2; i++)
      if (be[i]) bytes[a][i] <= x[8*i+:8];
  assign bytes_o = bytes[b];

  always_ff @(posedge clk) begin
    if (we) past[a] <= x;
    past_o <= past[b];
  end

  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) reset <= '{default: '0};
    else if (we) reset[a[1:0]] <= x;
  assign reset_o = reset[b[1:0]];

  always_ff @(posedge clk) begin
    if (we) lines[a[1:0]].tag <= x[7:0];
    if (other) lines[b[1:0]].data <= y[7:0];
  end
  assign member_o = lines[b[3:2]].tag ^ lines[a[3:2]].data;
endmodule
