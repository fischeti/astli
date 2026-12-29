// Targets that an index picks: the rest of what they are part of is written
// as it was, which a clocked process may read from the signal, and one that
// waits for no edge has to have written.
module top (
  input logic clk, rst_n, en,
  input logic [2:0] n,
  input logic [1:0] row, col,
  input logic [7:0] x, y,
  input logic [3:0] strobe,
  output logic [7:0] onehot, sliced, down, shifted, wide,
  output logic [5:0] past,
  output logic [7:0] stored, cleared, blocked, twice, mixed,
  output logic [31:0] word_o,
  output logic [3:0] bit_o, member_o,
  output logic [2:0] valid_o,
  output logic [11:0] data_o
);
  typedef struct packed {
    logic valid;
    logic [2:0] id;
    logic [3:0] data;
  } word_t;
  logic [31:0] memory[4];
  logic [7:0] rows[0:2];
  logic [2:0][3:0] cells;
  word_t entries[3];
  word_t [3:1] split;

  always_comb begin
    onehot = '0;
    onehot[n] = 1'b1;
    sliced = x;
    sliced[n[1:0]*2+:2] = y[1:0];
    down = x;
    down[(n | 3'd2)-:3] = y[2:0];
    past = '1;
    past[n] = x[0];
    shifted = '0;
    for (int i = 0; i < 4; i++) shifted[n + 3'(i)] = x[i];
  end
  // Outside the rows nothing is written, also not to the bits of another.
  always_comb begin
    rows = '{default: x};
    rows[row][n] = y[0];
    rows[col][3:0] = y[3:0];
    wide = rows[0] ^ rows[1] ^ rows[2];
    cells = {y[3:0], x};
    cells[row][col] = ~cells[row][col];
    bit_o = cells[0] ^ cells[1] ^ cells[2];
    entries = '{default: '0};
    entries[row].id[col[0]] = 1'b1;
    entries[col].data = x[3:0];
    member_o = {entries[0].id, entries[1].valid} ^ entries[2].data ^ entries[0].data;
  end
  always_ff @(posedge clk) begin
    if (en)
      for (int i = 0; i < 4; i++)
        if (strobe[i]) memory[row][8*i+:8] <= x ^ {2{4'(i)}};
  end
  assign word_o = memory[col];
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) stored <= '0;
    else if (en) stored[n] <= x[0];
    else if (strobe[0]) stored <= x;
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) cleared <= 8'hff;
    else begin
      cleared[n] <= 1'b0;
      if (en) cleared[7:4] <= x[7:4];
      cleared[row] <= 1'b1;
    end
  always_ff @(posedge clk) begin
    blocked[n] = x[0];
    twice <= blocked;
    twice[col] <= y[0];
  end
  // Each part has an enable of its own.
  always_ff @(posedge clk) begin
    if (en) mixed[3:0] <= x[3:0];
    if (strobe[1]) mixed[{1'b1, row}] <= y[0];
    if (strobe[2]) mixed[7] <= y[1];
  end
  // Only a member is written, whose others something else drives, or nothing.
  always_comb begin
    for (int i = 1; i < 4; i++) begin
      split[i].valid = 1'b0;
      split[i].data = x[3:0];
    end
    split[row].valid = y[0];
    if (en) split[col].data[n[1:0]] = y[1];
  end
  for (genvar i = 1; i < 4; i++) begin : gen_split
    if (i != 2) begin : gen_id
      assign split[i].id = x[6:4];
      assign valid_o[i - 1] = split[i].valid ^ ^split[i].id;
    end else begin : gen_no_id
      assign valid_o[i - 1] = split[i].valid;
    end
    assign data_o[4 * (i - 1) +: 4] = split[i].data;
  end
endmodule
