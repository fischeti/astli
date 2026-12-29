// A list may name a part of a signal, and what it reads of the rest is
// missing. An index of the list counts as waited for, and of what is read by
// an index any bit in the list may be the one.
module parts (
  input  logic [7:0] a_i,
  input  logic [3:0] b_i,
  input  logic [1:0] at_i,
  output logic [6:0] y_o
);
  typedef struct packed {
    logic       valid;
    logic [2:0] data;
  } entry_t;
  entry_t entry;
  assign entry = b_i;

  logic [3:0][1:0] words;
  assign words = a_i;
  logic [1:0] rows [4];
  assign rows = '{a_i[1:0], a_i[3:2], a_i[5:4], a_i[7:6]};

  // Lacks `a_i[7:4]`.
  always @(a_i[3:0]) y_o[0] = ^a_i;

  // Lacks `entry.data`.
  always @(entry.valid) y_o[1] = entry.valid & |entry.data;

  // Lacks the index.
  always @(words) y_o[2] = words[at_i][0];

  // Each of these is complete.
  always @(a_i[3:0] or a_i[7:4]) y_o[3] = ^a_i;
  always @(words[at_i]) y_o[4] = words[at_i][0];
  always @(rows[at_i][0]) y_o[5] = rows[at_i][0];
  always @(entry.valid, entry.data) y_o[6] = ^entry;
endmodule
