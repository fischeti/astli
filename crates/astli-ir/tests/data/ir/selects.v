module top (
  input wire [7:0] down,
  input wire [7:0] up,
  input wire [7:0] offset,
  input wire [19:0] words,
  input wire [17:0] first,
  input wire [23:0] last,
  input wire [2:0] n,
  input wire [3:0] i,
  output wire [3:0] constant_down,
  output wire [3:0] constant_up,
  output wire [3:0] constant_offset,
  output wire [9:0] constant_words,
  output wire [5:0] constant_first,
  output wire [5:0] constant_last,
  output wire [3:0] bits,
  output wire [4:0] word,
  output wire nested,
  output wire [5:0] element_first,
  output wire [5:0] element_last,
  output wire [1:0] slice_down,
  output wire [1:0] slice_up,
  output wire [1:0] slice_minus,
  output wire [9:0] slice_words,
  output wire [7:0] put_down,
  output wire [7:0] put_up,
  output wire [17:0] put_first,
  output wire [1:0] above,
  output wire [1:0] below
);
  wire v8 = down[n];
  wire [2:0] v12 = 3'h7 - n;
  wire v13 = up[v12];
  wire [3:0] v17 = {1'h0, n};
  wire [3:0] v19 = v17 + 4'hc;
  wire v20 = v19 < 4'd8 ? offset[v19[2:0]] : 1'bx;
  wire v23 = i < 4'd8 ? down[i[2:0]] : 1'bx;
  wire [3:0] v24 = {v8, v13, v20, v23};
  wire [5:0] v28 = {3'h0, n};
  wire [5:0] v30 = v28 * 6'h5;
  wire [4:0] v31 = v30 < 6'd20 ? words[v30[4:0] +: 5] : 5'bx;
  wire [3:0] v35 = {2'h0, n[1:0]};
  wire [3:0] v37 = v35 * 4'h5;
  wire [4:0] v38 = words[v37 +: 5];
  wire v40 = v38[n];
  wire [5:0] v44 = {3'h0, n};
  wire [5:0] v46 = v44 * 6'h6;
  wire [5:0] v47 = v46 < 6'd18 ? first[v46[4:0] +: 6] : 6'bx;
  wire [5:0] v51 = {3'h0, n};
  wire [5:0] v53 = 6'h4 - v51;
  wire [5:0] v55 = v53 * 6'h6;
  wire [5:0] v56 = v55 < 6'd24 ? last[v55[4:0] +: 6] : 6'bx;
  wire [1:0] v59 = down[n[1:0] +: 2];
  wire [2:0] v63 = {1'h0, n[1:0]};
  wire [2:0] v65 = 3'h6 - v63;
  wire [1:0] v66 = up[v65 +: 2];
  wire [31:0] v70 = {30'h0, n[1:0]};
  wire [31:0] v71 = 32'h7 - v70;
  wire [8:0] v74 = {down, 1'bx};
  wire [1:0] v75 = v71 < 32'd9 ? v74[v71[3:0] +: 2] : 2'bx;
  wire [2:0] v79 = {2'h0, n[0]};
  wire [2:0] v81 = v79 * 3'h5;
  wire [9:0] v82 = words[v81 +: 10];
  wire [1:0] v93 = {1'bx, 1'bx};
  assign constant_down = down[5:2];
  assign constant_up = up[5:2];
  assign constant_offset = offset[3:0];
  assign constant_words = words[14:5];
  assign constant_first = first[5:0];
  assign constant_last = last[23:18];
  assign bits = v24;
  assign word = v31;
  assign nested = v40;
  assign element_first = v47;
  assign element_last = v56;
  assign slice_down = v59;
  assign slice_up = v66;
  assign slice_minus = v75;
  assign slice_words = v82;
  assign put_down[7:6] = down[2:1];
  assign put_down[0] = down[0];
  assign put_down[5:1] = 5'h0;
  assign put_up[7:5] = down[2:0];
  assign put_up[4:0] = 5'h1f;
  assign put_first[5:0] = first[17:12];
  assign put_first[17:6] = first[11:0];
  assign above = 2'bx;
  assign below = v93;
endmodule
