// Which bits a select has. They are numbered from a signal's lowest,
// whichever way its range is written, and an unpacked array's from the
// element of its left bound. An index that is computed is taken to a bit
// at a width where none it can hold wraps, so one that is past the end, or
// is negative, reads nothing.
module top (
  input logic [7:0] down,
  input logic [0:7] up,
  input logic signed [11:4] offset,
  input logic [3:0][4:0] words,
  input logic [5:0] first[3],
  input logic [5:0] last[4:1],
  input logic [2:0] n,
  input logic signed [3:0] i,
  output logic [3:0] constant_down, constant_up, constant_offset,
  output logic [9:0] constant_words,
  output logic [5:0] constant_first, constant_last,
  output logic [3:0] bits,
  output logic [4:0] word,
  output logic nested,
  output logic [5:0] element_first, element_last,
  output logic [1:0] slice_down, slice_up, slice_minus,
  output logic [9:0] slice_words,
  output logic [7:0] put_down,
  output logic [0:7] put_up,
  output logic [5:0] put_first[3],
  output logic [1:0] above, below
);
  assign constant_down = down[5:2], constant_up = up[2:5], constant_offset = offset[4+:4];
  assign constant_words = words[2:1], constant_first = first[0], constant_last = last[1];
  assign bits = {down[n], up[n], offset[n], down[i]};
  assign word = words[n];
  assign nested = words[n[1:0]][n];
  assign element_first = first[n], element_last = last[n];
  assign slice_down = down[n[1:0]+:2], slice_up = up[n[1:0]+:2], slice_minus = down[7-n[1:0]-:2];
  assign slice_words = words[n[0]+:2];
  assign {put_down[7:6], put_down[0]} = down[2:0], put_down[5:1] = '0;
  assign put_up[0:2] = down[2:0], put_up[3+:5] = '1;
  assign put_first[0] = first[2], put_first[1:2] = first[0:1];
  assign above = down[9:8], below = {up[-1], offset[3]};
endmodule
