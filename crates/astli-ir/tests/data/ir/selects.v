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
  wire [5:0] v27_at = n * 6'd5;
  wire [4:0] v27 = v27_at < 6'd20 ? words[v27_at[4:0] +: 5] : 5'bx;
  wire [4:0] v30_at = n[1:0] * 5'd5;
  wire [4:0] v30 = words[v30_at +: 5];
  wire v32 = v30[n];
  wire [5:0] v35_at = n * 6'd6;
  wire [5:0] v35 = v35_at < 6'd18 ? first[v35_at[4:0] +: 6] : 6'bx;
  wire [2:0] v39 = 3'h4 - n;
  wire [5:0] v40_at = v39 * 6'd6;
  wire [5:0] v40 = v40_at < 6'd24 ? last[v40_at[4:0] +: 6] : 6'bx;
  wire [1:0] v43 = down[n[1:0] +: 2];
  wire [2:0] v47 = {1'h0, n[1:0]};
  wire [2:0] v49 = 3'h6 - v47;
  wire [1:0] v50 = up[v49 +: 2];
  wire [31:0] v54 = {30'h0, n[1:0]};
  wire [31:0] v55 = 32'h7 - v54;
  wire [8:0] v58 = {down, 1'bx};
  wire [1:0] v59 = v55 < 32'd9 ? v58[v55[3:0] +: 2] : 2'bx;
  wire [3:0] v62_at = n[0] * 4'd5;
  wire [9:0] v62 = words[v62_at +: 10];
  wire [1:0] v73 = {1'bx, 1'bx};
  assign constant_down = down[5:2];
  assign constant_up = up[5:2];
  assign constant_offset = offset[3:0];
  assign constant_words = words[14:5];
  assign constant_first = first[5:0];
  assign constant_last = last[23:18];
  assign bits = v24;
  assign word = v27;
  assign nested = v32;
  assign element_first = v35;
  assign element_last = v40;
  assign slice_down = v43;
  assign slice_up = v50;
  assign slice_minus = v59;
  assign slice_words = v62;
  assign put_down[7:6] = down[2:1];
  assign put_down[0] = down[0];
  assign put_down[5:1] = 5'h0;
  assign put_up[7:5] = down[2:0];
  assign put_up[4:0] = 5'h1f;
  assign put_first[5:0] = first[17:12];
  assign put_first[17:6] = first[11:0];
  assign above = 2'bx;
  assign below = v73;
endmodule
