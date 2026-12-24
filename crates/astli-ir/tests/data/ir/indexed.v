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
  output wire [3:0] member_o
);
  wire [127:0] memory;
  wire [23:0] rows;
  wire [11:0] cells;
  wire [23:0] entries;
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
  wire [4:0] v53 = {3'h0, row};
  wire [4:0] v55 = v53 * 5'h8;
  wire [7:0] v56 = v49[v55 +: 8];
  wire [7:0] v58 = (v56 & ~({7'h0, {1{1'b1}}} << n)) | ({7'h0, y[0]} << n);
  wire [4:0] v61 = {3'h0, row};
  wire [4:0] v63 = v61 * 5'h8;
  wire [23:0] v64 = (v49 & ~({16'h0, {8{1'b1}}} << v63)) | ({16'h0, v58} << v63);
  wire [4:0] v68 = {3'h0, col};
  wire [4:0] v70 = v68 * 5'h8;
  wire [7:0] v71 = v64[v70 +: 8];
  wire [3:0] v72 = v71[7:4];
  wire [7:0] v73 = {v72, y[3:0]};
  wire [4:0] v76 = {3'h0, col};
  wire [4:0] v78 = v76 * 5'h8;
  wire [23:0] v79 = (v64 & ~({16'h0, {8{1'b1}}} << v78)) | ({16'h0, v73} << v78);
  wire [7:0] v80 = v79[7:0];
  wire [7:0] v81 = v79[15:8];
  wire [7:0] v82 = v80 ^ v81;
  wire [7:0] v83 = v79[23:16];
  wire [7:0] v84 = v82 ^ v83;
  wire [11:0] v87 = {y[3:0], x};
  wire [3:0] v90 = {2'h0, row};
  wire [3:0] v92 = v90 * 4'h4;
  wire [3:0] v93 = v87[v92 +: 4];
  wire v95 = v93[col];
  wire v96 = ~v95;
  wire [3:0] v99 = {2'h0, row};
  wire [3:0] v101 = v99 * 4'h4;
  wire [3:0] v102 = v87[v101 +: 4];
  wire [3:0] v104 = (v102 & ~({3'h0, {1{1'b1}}} << col)) | ({3'h0, v96} << col);
  wire [3:0] v107 = {2'h0, row};
  wire [3:0] v109 = v107 * 4'h4;
  wire [11:0] v110 = (v87 & ~({8'h0, {4{1'b1}}} << v109)) | ({8'h0, v104} << v109);
  wire [3:0] v111 = v110[3:0];
  wire [3:0] v112 = v110[7:4];
  wire [3:0] v113 = v111 ^ v112;
  wire [3:0] v114 = v110[11:8];
  wire [3:0] v115 = v113 ^ v114;
  wire [23:0] v116 = 24'h0;
  wire [4:0] v120 = {3'h0, row};
  wire [4:0] v122 = v120 * 5'h8;
  wire [7:0] v123 = v116[v122 +: 8];
  wire [2:0] v124 = v123[6:4];
  wire [2:0] v126 = (v124 & ~({2'h0, {1{1'b1}}} << col[0])) | ({2'h0, 1'h1} << col[0]);
  wire [4:0] v129 = {3'h0, row};
  wire [4:0] v131 = v129 * 5'h8;
  wire [7:0] v132 = v116[v131 +: 8];
  wire v133 = v132[7];
  wire [3:0] v134 = v132[3:0];
  wire [7:0] v135 = {v133, v126, v134};
  wire [4:0] v138 = {3'h0, row};
  wire [4:0] v140 = v138 * 5'h8;
  wire [23:0] v141 = (v116 & ~({16'h0, {8{1'b1}}} << v140)) | ({16'h0, v135} << v140);
  wire [4:0] v145 = {3'h0, col};
  wire [4:0] v147 = v145 * 5'h8;
  wire [7:0] v148 = v141[v147 +: 8];
  wire [3:0] v149 = v148[7:4];
  wire [7:0] v150 = {v149, x[3:0]};
  wire [4:0] v153 = {3'h0, col};
  wire [4:0] v155 = v153 * 5'h8;
  wire [23:0] v156 = (v141 & ~({16'h0, {8{1'b1}}} << v155)) | ({16'h0, v150} << v155);
  wire [2:0] v157 = v156[6:4];
  wire v158 = v156[15];
  wire [3:0] v159 = {v157, v158};
  wire [3:0] v160 = v156[19:16];
  wire [3:0] v161 = v159 ^ v160;
  wire [3:0] v162 = v156[3:0];
  wire [3:0] v163 = v161 ^ v162;
  wire [7:0] v169 = x ^ 8'h0;
  wire [6:0] v173 = {5'h0, row};
  wire [6:0] v175 = v173 * 7'h20;
  wire [31:0] v176 = memory[v175 +: 32];
  wire [23:0] v177 = v176[31:8];
  wire [31:0] v178 = {v177, v169};
  wire [6:0] v182 = {5'h0, row};
  wire [6:0] v184 = v182 * 7'h20;
  wire [127:0] v185 = (memory & ~({96'h0, {32{1'b1}}} << v184)) | ({96'h0, v178} << v184);
  wire [7:0] v189 = x ^ 8'h11;
  wire [127:0] v192 = strobe[0] ? v185 : memory;
  wire [6:0] v194 = {5'h0, row};
  wire [6:0] v196 = v194 * 7'h20;
  wire [31:0] v197 = v192[v196 +: 32];
  wire [15:0] v198 = v197[31:16];
  wire [7:0] v199 = v197[7:0];
  wire [31:0] v200 = {v198, v189, v199};
  wire [127:0] v203 = strobe[0] ? v185 : memory;
  wire [6:0] v205 = {5'h0, row};
  wire [6:0] v207 = v205 * 7'h20;
  wire [127:0] v208 = (v203 & ~({96'h0, {32{1'b1}}} << v207)) | ({96'h0, v200} << v207);
  wire [127:0] v209 = strobe[1] ? v208 : v185;
  wire v210 = strobe[1] | strobe[0];
  wire [7:0] v214 = x ^ 8'h22;
  wire [127:0] v217 = v210 ? v209 : memory;
  wire [6:0] v219 = {5'h0, row};
  wire [6:0] v221 = v219 * 7'h20;
  wire [31:0] v222 = v217[v221 +: 32];
  wire [7:0] v223 = v222[31:24];
  wire [15:0] v224 = v222[15:0];
  wire [31:0] v225 = {v223, v214, v224};
  wire [127:0] v228 = v210 ? v209 : memory;
  wire [6:0] v230 = {5'h0, row};
  wire [6:0] v232 = v230 * 7'h20;
  wire [127:0] v233 = (v228 & ~({96'h0, {32{1'b1}}} << v232)) | ({96'h0, v225} << v232);
  wire [127:0] v234 = strobe[2] ? v233 : v209;
  wire v235 = strobe[2] | v210;
  wire [7:0] v239 = x ^ 8'h33;
  wire [127:0] v242 = v235 ? v234 : memory;
  wire [6:0] v244 = {5'h0, row};
  wire [6:0] v246 = v244 * 7'h20;
  wire [31:0] v247 = v242[v246 +: 32];
  wire [23:0] v248 = v247[23:0];
  wire [31:0] v249 = {v239, v248};
  wire [127:0] v252 = v235 ? v234 : memory;
  wire [6:0] v254 = {5'h0, row};
  wire [6:0] v256 = v254 * 7'h20;
  wire [127:0] v257 = (v252 & ~({96'h0, {32{1'b1}}} << v256)) | ({96'h0, v249} << v256);
  wire [127:0] v258 = strobe[3] ? v257 : v234;
  wire v259 = strobe[3] | v235;
  wire v260 = en & v259;
  wire [6:0] v264 = {5'h0, col};
  wire [6:0] v266 = v264 * 7'h20;
  wire [31:0] v267 = memory[v266 +: 32];
  wire [7:0] v275 = (stored & ~({7'h0, {1{1'b1}}} << n)) | ({7'h0, x[0]} << n);
  wire [7:0] v278 = en ? v275 : x;
  wire v279 = en | strobe[0];
  wire [7:0] v286 = (cleared & ~({7'h0, {1{1'b1}}} << n)) | ({7'h0, 1'h0} << n);
  wire [3:0] v289 = v286[3:0];
  wire [3:0] v290 = v286[7:4];
  wire [3:0] v291 = en ? x[7:4] : v290;
  wire [7:0] v294 = {v291, v289};
  wire [7:0] v295 = (v294 & ~({7'h0, {1{1'b1}}} << row)) | ({7'h0, 1'h1} << row);
  wire [7:0] v300 = (blocked & ~({7'h0, {1{1'b1}}} << n)) | ({7'h0, x[0]} << n);
  wire [7:0] v303 = (v300 & ~({7'h0, {1{1'b1}}} << col)) | ({7'h0, y[0]} << col);
  wire [2:0] v311 = {1'h1, row};
  wire [3:0] v313 = en ? x[3:0] : mixed[3:0];
  wire [7:0] v315 = {mixed[7:4], v313};
  wire [7:0] v316 = (v315 & ~({7'h0, {1{1'b1}}} << v311)) | ({7'h0, y[0]} << v311);
  wire [3:0] v317 = v316[3:0];
  wire [3:0] v318 = strobe[1] ? v317 : x[3:0];
  wire v319 = strobe[1] | en;
  wire [2:0] v322 = v316[6:4];
  wire v323 = v316[7];
  wire v324 = strobe[2] ? y[1] : v323;
  wire v325 = strobe[2] | strobe[1];
  assign onehot = v3;
  assign sliced = v11;
  assign down = v20;
  assign shifted = v45;
  assign past = v24;
  assign wide = v84;
  assign bit_o = v115;
  assign member_o = v163;
  assign rows = v79;
  assign cells = v110;
  assign entries = v156;
  reg [127:0] r11;
  always @(posedge clk)
    if (v260) r11 <= v258;
  assign memory = r11;
  assign word_o = v267;
  reg [7:0] r13;
  always @(posedge clk or negedge rst_n)
    if (!rst_n) r13 <= 8'h0;
    else if (v279) r13 <= v278;
  assign stored = r13;
  reg [7:0] r14;
  always @(posedge clk or negedge rst_n)
    if (!rst_n) r14 <= 8'hff;
    else r14 <= v295;
  assign cleared = r14;
  reg [7:0] r15;
  always @(posedge clk)
    r15 <= v300;
  assign blocked = r15;
  reg [7:0] r16;
  always @(posedge clk)
    r16 <= v303;
  assign twice = r16;
  reg [3:0] r17;
  always @(posedge clk)
    if (v319) r17 <= v318;
  assign mixed[3:0] = r17;
  reg [2:0] r18;
  always @(posedge clk)
    if (strobe[1]) r18 <= v322;
  assign mixed[6:4] = r18;
  reg r19;
  always @(posedge clk)
    if (v325) r19 <= v324;
  assign mixed[7] = r19;
endmodule
