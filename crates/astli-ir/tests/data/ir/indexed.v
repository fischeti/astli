module top (
  input wire clk,
  input wire rst_n,
  input wire en,
  input wire [2:0] n,
  input wire [1:0] row,
  input wire [1:0] col,
  input wire [7:0] x,
  input wire [7:0] y,
  input wire [3:0] strobe,
  output wire [7:0] onehot,
  output wire [7:0] sliced,
  output wire [7:0] down,
  output wire [7:0] shifted,
  output wire [7:0] wide,
  output wire [5:0] past,
  output wire [7:0] stored,
  output wire [7:0] cleared,
  output wire [7:0] blocked,
  output wire [7:0] twice,
  output wire [7:0] mixed,
  output wire [31:0] word_o,
  output wire [3:0] bit_o,
  output wire [3:0] member_o,
  output wire [2:0] valid_o,
  output wire [11:0] data_o
);
  wire [127:0] memory;
  wire [23:0] rows;
  wire [11:0] cells;
  wire [23:0] entries;
  wire [23:0] split;
  wire [7:0] v3 = (8'h0 & ~({7'h0, {1{1'b1}}} << n)) | ({7'h0, 1'h1} << n);
  wire [31:0] v8 = {30'h0, n[1:0]};
  wire [31:0] v10 = v8 * 32'h2;
  wire [7:0] v11 = (x & ~({6'h0, {2{1'b1}}} << v10)) | ({6'h0, y[1:0]} << v10);
  wire [2:0] v16 = n | 3'h2;
  wire [9:0] v18 = {x, 2'bx};
  wire [9:0] v19 = (v18 & ~({7'h0, {3{1'b1}}} << v16)) | ({7'h0, y[2:0]} << v16);
  wire [7:0] v20 = v19[9:2];
  wire [5:0] v24 = (6'h3f & ~({5'h0, {1{1'b1}}} << n)) | ({5'h0, x[0]} << n);
  wire [2:0] v29 = n + 3'h0;
  wire [7:0] v30 = (8'h0 & ~({7'h0, {1{1'b1}}} << v29)) | ({7'h0, x[0]} << v29);
  wire [2:0] v34 = n + 3'h1;
  wire [7:0] v35 = (v30 & ~({7'h0, {1{1'b1}}} << v34)) | ({7'h0, x[1]} << v34);
  wire [2:0] v39 = n + 3'h2;
  wire [7:0] v40 = (v35 & ~({7'h0, {1{1'b1}}} << v39)) | ({7'h0, x[2]} << v39);
  wire [2:0] v44 = n + 3'h3;
  wire [7:0] v45 = (v40 & ~({7'h0, {1{1'b1}}} << v44)) | ({7'h0, x[3]} << v44);
  wire [23:0] v49 = {x, x, x};
  wire [5:0] v52_at = row * 6'd8;
  wire [7:0] v52 = v52_at < 6'd24 ? v49[v52_at[4:0] +: 8] : 8'bx;
  wire [7:0] v54 = (v52 & ~({7'h0, {1{1'b1}}} << n)) | ({7'h0, y[0]} << n);
  wire [5:0] v56_at = row * 6'd8;
  wire [23:0] v56 = (v49 & ~({16'h0, {8{1'b1}}} << v56_at)) | ({16'h0, v54} << v56_at);
  wire [5:0] v59_at = col * 6'd8;
  wire [23:0] v59 = (v56 & ~({20'h0, {4{1'b1}}} << v59_at)) | ({20'h0, y[3:0]} << v59_at);
  wire [7:0] v60 = v59[7:0];
  wire [7:0] v61 = v59[15:8];
  wire [7:0] v62 = v60 ^ v61;
  wire [7:0] v63 = v59[23:16];
  wire [7:0] v64 = v62 ^ v63;
  wire [11:0] v67 = {y[3:0], x};
  wire [4:0] v69_at = row * 5'd4;
  wire [3:0] v69 = v69_at < 5'd12 ? v67[v69_at[3:0] +: 4] : 4'bx;
  wire v71 = v69[col];
  wire v72 = ~v71;
  wire [4:0] v74_at = row * 5'd4;
  wire [3:0] v74 = v74_at < 5'd12 ? v67[v74_at[3:0] +: 4] : 4'bx;
  wire [3:0] v76 = (v74 & ~({3'h0, {1{1'b1}}} << col)) | ({3'h0, v72} << col);
  wire [4:0] v78_at = row * 5'd4;
  wire [11:0] v78 = (v67 & ~({8'h0, {4{1'b1}}} << v78_at)) | ({8'h0, v76} << v78_at);
  wire [3:0] v79 = v78[3:0];
  wire [3:0] v80 = v78[7:4];
  wire [3:0] v81 = v79 ^ v80;
  wire [3:0] v82 = v78[11:8];
  wire [3:0] v83 = v81 ^ v82;
  wire [23:0] v84 = 24'h0;
  wire [5:0] v87_at = row * 6'd8;
  wire [7:0] v87 = v87_at < 6'd24 ? v84[v87_at[4:0] +: 8] : 8'bx;
  wire [2:0] v88 = v87[6:4];
  wire [2:0] v90 = (v88 & ~({2'h0, {1{1'b1}}} << col[0])) | ({2'h0, 1'h1} << col[0]);
  wire [5:0] v92_at = row * 6'd8 + 6'd4;
  wire [23:0] v92 = (v84 & ~({21'h0, {3{1'b1}}} << v92_at)) | ({21'h0, v90} << v92_at);
  wire [5:0] v95_at = col * 6'd8;
  wire [23:0] v95 = (v92 & ~({20'h0, {4{1'b1}}} << v95_at)) | ({20'h0, x[3:0]} << v95_at);
  wire [2:0] v96 = v95[6:4];
  wire v97 = v95[15];
  wire [3:0] v98 = {v96, v97};
  wire [3:0] v99 = v95[19:16];
  wire [3:0] v100 = v98 ^ v99;
  wire [3:0] v101 = v95[3:0];
  wire [3:0] v102 = v100 ^ v101;
  wire [7:0] v108 = x ^ 8'h0;
  wire [7:0] v111_at = row * 8'd32;
  wire [127:0] v111 = (memory & ~({120'h0, {8{1'b1}}} << v111_at)) | ({120'h0, v108} << v111_at);
  wire [127:0] v113 = strobe[0] ? v111 : memory;
  wire [7:0] v117 = x ^ 8'h11;
  wire [7:0] v119_at = row * 8'd32 + 8'd8;
  wire [127:0] v119 = (v113 & ~({120'h0, {8{1'b1}}} << v119_at)) | ({120'h0, v117} << v119_at);
  wire [127:0] v120 = strobe[1] ? v119 : v113;
  wire [7:0] v124 = x ^ 8'h22;
  wire [7:0] v126_at = row * 8'd32 + 8'd16;
  wire [127:0] v126 = (v120 & ~({120'h0, {8{1'b1}}} << v126_at)) | ({120'h0, v124} << v126_at);
  wire [127:0] v127 = strobe[2] ? v126 : v120;
  wire [7:0] v131 = x ^ 8'h33;
  wire [7:0] v133_at = row * 8'd32 + 8'd24;
  wire [127:0] v133 = (v127 & ~({120'h0, {8{1'b1}}} << v133_at)) | ({120'h0, v131} << v133_at);
  wire [127:0] v134 = strobe[3] ? v133 : v127;
  wire [127:0] v136 = en ? v134 : memory;
  wire [7:0] v139_at = col * 8'd32;
  wire [31:0] v139 = v139_at < 8'd128 ? memory[v139_at[6:0] +: 32] : 32'bx;
  wire [7:0] v147 = (stored & ~({7'h0, {1{1'b1}}} << n)) | ({7'h0, x[0]} << n);
  wire [7:0] v151 = strobe[0] ? x : stored;
  wire [7:0] v152 = en ? v147 : v151;
  wire [7:0] v159 = (cleared & ~({7'h0, {1{1'b1}}} << n)) | ({7'h0, 1'h0} << n);
  wire [3:0] v162 = v159[3:0];
  wire [7:0] v163 = {x[7:4], v162};
  wire [7:0] v164 = en ? v163 : v159;
  wire [7:0] v167 = (v164 & ~({7'h0, {1{1'b1}}} << row)) | ({7'h0, 1'h1} << row);
  wire [7:0] v172 = (blocked & ~({7'h0, {1{1'b1}}} << n)) | ({7'h0, x[0]} << n);
  wire [7:0] v175 = (v172 & ~({7'h0, {1{1'b1}}} << col)) | ({7'h0, y[0]} << col);
  wire [2:0] v183 = {1'h1, row};
  wire [3:0] v185 = en ? x[3:0] : mixed[3:0];
  wire [7:0] v187 = {mixed[7:4], v185};
  wire [7:0] v188 = (v187 & ~({7'h0, {1{1'b1}}} << v183)) | ({7'h0, y[0]} << v183);
  wire [3:0] v190 = en ? x[3:0] : mixed[3:0];
  wire [7:0] v192 = {mixed[7:4], v190};
  wire [7:0] v193 = strobe[1] ? v188 : v192;
  wire [6:0] v196 = v193[6:0];
  wire [7:0] v197 = {y[1], v196};
  wire [7:0] v198 = strobe[2] ? v197 : v193;
  wire [1:0] v206 = row + 2'h3;
  wire [2:0] v207 = (3'h0 & ~({2'h0, {1{1'b1}}} << v206)) | ({2'h0, y[0]} << v206);
  wire v208 = v207[0];
  wire v209 = v207[1];
  wire v210 = v207[2];
  wire [23:0] v217 = {v210, split[22:20], x[3:0], v209, split[14:12], x[3:0], v208, split[6:4], x[3:0]};
  wire [1:0] v219 = col + 2'h3;
  wire [5:0] v220_at = v219 * 6'd8;
  wire [7:0] v220 = v220_at < 6'd24 ? v217[v220_at[4:0] +: 8] : 8'bx;
  wire [3:0] v221 = v220[3:0];
  wire [3:0] v223 = (v221 & ~({3'h0, {1{1'b1}}} << n[1:0])) | ({3'h0, y[1]} << n[1:0]);
  wire [11:0] v225 = {x[3:0], x[3:0], x[3:0]};
  wire [1:0] v227 = col + 2'h3;
  wire [4:0] v228_at = v227 * 5'd4;
  wire [11:0] v228 = (v225 & ~({8'h0, {4{1'b1}}} << v228_at)) | ({8'h0, v223} << v228_at);
  wire [3:0] v229 = v228[3:0];
  wire [3:0] v230 = v228[7:4];
  wire [3:0] v231 = v228[11:8];
  wire [3:0] v232 = en ? v229 : x[3:0];
  wire [3:0] v233 = en ? v230 : x[3:0];
  wire [3:0] v234 = en ? v231 : x[3:0];
  wire [4:0] v235 = {v233, v208};
  wire [4:0] v236 = {v234, v209};
  wire v241 = ^split[6:4];
  wire v242 = split[7] ^ v241;
  wire v249 = ^split[22:20];
  wire v250 = split[23] ^ v249;
  assign onehot = v3;
  assign sliced = v11;
  assign down = v20;
  assign shifted = v45;
  assign past = v24;
  assign wide = v64;
  assign bit_o = v83;
  assign member_o = v102;
  assign rows = v59;
  assign cells = v78;
  assign entries = v95;
  reg [127:0] r11;
  always @(posedge clk)
    r11 <= v136;
  assign memory = r11;
  assign word_o = v139;
  reg [7:0] r13;
  always @(posedge clk or negedge rst_n)
    if (!rst_n) r13 <= 8'h0;
    else r13 <= v152;
  assign stored = r13;
  reg [7:0] r14;
  always @(posedge clk or negedge rst_n)
    if (!rst_n) r14 <= 8'hff;
    else r14 <= v167;
  assign cleared = r14;
  reg [7:0] r15;
  always @(posedge clk)
    r15 <= v172;
  assign blocked = r15;
  reg [7:0] r16;
  always @(posedge clk)
    r16 <= v175;
  assign twice = r16;
  reg [7:0] r17;
  always @(posedge clk)
    r17 <= v198;
  assign mixed = r17;
  assign split[3:0] = v232;
  assign split[11:7] = v235;
  assign split[19:15] = v236;
  assign split[23] = v210;
  assign data_o[3:0] = split[3:0];
  assign split[6:4] = x[6:4];
  assign valid_o[0] = v242;
  assign data_o[7:4] = split[11:8];
  assign valid_o[1] = split[15];
  assign data_o[11:8] = split[19:16];
  assign split[22:20] = x[6:4];
  assign valid_o[2] = v250;
endmodule
