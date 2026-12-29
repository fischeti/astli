module top (
  input wire clk,
  input wire a,
  input wire b,
  input wire [7:0] x,
  input wire [7:0] y,
  input wire [3:0] s,
  output wire [7:0] assigned,
  output wire [7:0] defaulted,
  output wire [7:0] early,
  output wire [7:0] named,
  output wire [7:0] ones,
  output wire [7:0] looped,
  output wire [7:0] seen,
  output wire [7:0] high,
  output wire [7:0] low,
  output wire [7:0] swapped_x,
  output wire [7:0] swapped_y,
  output wire [7:0] stepped,
  output wire [7:0] chosen,
  output wire [7:0] raised,
  output wire [7:0] connected,
  output wire [7:0] outside,
  output wire [7:0] extended,
  output wire [7:0] packed_o,
  output wire [7:0] registered
);
  wire [7:0] shared;
  wire [7:0] v2 = {x[6:0], 1'h0};
  wire [7:0] v6 = x[7] ? 8'h1b : 8'h0;
  wire [7:0] v7 = v2 ^ v6;
  wire [6:0] v8 = v7[6:0];
  wire [7:0] v10 = {v8, 1'h0};
  wire v11 = v7[7];
  wire [7:0] v14 = v11 ? 8'h1b : 8'h0;
  wire [7:0] v15 = v10 ^ v14;
  wire [7:0] v18 = {y[6:0], 1'h0};
  wire [7:0] v22 = y[7] ? 8'h1b : 8'h0;
  wire [7:0] v23 = v18 ^ v22;
  wire [7:0] v24 = v15 ^ v23;
  wire [7:0] v27 = {x[6:0], 1'h0};
  wire [7:0] v31 = x[7] ? 8'h1b : 8'h0;
  wire [7:0] v32 = v27 ^ v31;
  wire v33 = v32[0];
  wire v34 = v32[1];
  wire v35 = v32[2];
  wire v36 = v32[3];
  wire v37 = v32[4];
  wire v38 = v32[5];
  wire v39 = v32[6];
  wire v40 = v32[7];
  wire [7:0] v41 = {v33, v34, v35, v36, v37, v38, v39, v40};
  wire [7:0] v50 = {y[0], y[1], y[2], y[3], y[4], y[5], y[6], y[7]};
  wire [7:0] v51 = v41 ^ v50;
  wire [6:0] v55 = a ? 7'h55 : 7'h0;
  wire [7:0] v56 = {a, v55};
  wire [6:0] v60 = b ? x[6:0] : 7'h0;
  wire [7:0] v61 = {b, v60};
  wire [63:0] v62 = 64'h500000003;
  wire [6:0] v64_at = x[0] * 7'd32;
  wire [31:0] v64 = v64_at < 7'd64 ? v62[v64_at[5:0] +: 32] : 32'bx;
  wire [31:0] v66 = v64 - 32'h1;
  wire [31:0] v68 = 32'h1 << v66;
  wire [31:0] v70 = v68 - 32'h1;
  wire [7:0] v71 = v70[7:0];
  wire [31:0] v75 = {29'h0, y[2:0]};
  wire [31:0] v76 = 32'h1 << v75;
  wire [7:0] v77 = v76[7:0];
  wire [7:0] v78 = v71 + v77;
  wire [31:0] v82 = {{28{s[3]}}, s};
  wire [31:0] v83 = 32'h1 << v82;
  wire [7:0] v84 = v83[7:0];
  wire [7:0] v85 = v78 + v84;
  wire v89 = x == 8'hff;
  wire [7:0] v93 = x[0] ? 8'h0 : 8'h1;
  wire v94 = x[0] | v89;
  wire [7:0] v97 = x[1] ? 8'h1 : v93;
  wire v98 = x[1] | v94;
  wire [7:0] v101 = x[2] ? 8'h2 : v97;
  wire v102 = x[2] | v98;
  wire [7:0] v105 = x[3] ? 8'h3 : v101;
  wire v106 = x[3] | v102;
  wire [7:0] v109 = x[4] ? 8'h4 : v105;
  wire v110 = x[4] | v106;
  wire [7:0] v113 = x[5] ? 8'h5 : v109;
  wire v114 = x[5] | v110;
  wire [7:0] v117 = y[5] ? v113 : 8'h40;
  wire v118 = ~y[5];
  wire v119 = v118 | v114;
  wire [7:0] v122 = x[6] ? 8'h6 : v117;
  wire v123 = x[6] | v119;
  wire [7:0] v126 = x[7] ? 8'h7 : v122;
  wire v127 = x[7] | v123;
  wire [7:0] v129 = x[7] ? v126 : 8'h80;
  wire v130 = ~x[7];
  wire v131 = v130 | v127;
  wire [7:0] v132 = x[6] ? v122 : v129;
  wire v133 = x[6] ? v123 : v131;
  wire [7:0] v134 = v118 ? v117 : v132;
  wire v135 = v118 ? v119 : v133;
  wire [7:0] v136 = x[5] ? v113 : v134;
  wire v137 = x[5] ? v114 : v135;
  wire [7:0] v138 = x[4] ? v109 : v136;
  wire v139 = x[4] ? v110 : v137;
  wire [7:0] v140 = x[3] ? v105 : v138;
  wire v141 = x[3] ? v106 : v139;
  wire [7:0] v142 = x[2] ? v101 : v140;
  wire v143 = x[2] ? v102 : v141;
  wire [7:0] v144 = x[1] ? v97 : v142;
  wire v145 = x[1] ? v98 : v143;
  wire [7:0] v146 = x[0] ? v93 : v144;
  wire v147 = x[0] ? v94 : v145;
  wire [7:0] v148 = v89 ? 8'h1 : v146;
  wire v149 = v89 | v147;
  wire [7:0] v150 = v149 ? v148 : 8'bx;
  wire [3:0] v153 = ~x[7:4];
  wire [3:0] v156 = a ? v153 : x[3:0];
  wire [7:0] v157 = {x[7:4], v156};
  wire v160 = x[1:0] == 2'h0;
  wire v162 = x[1:0] == 2'h1;
  wire [7:0] v167 = x & y;
  wire [7:0] v168 = v160 ? x : v162 ? y : v167;
  wire v171 = y[1:0] == 2'h0;
  wire v173 = y[1:0] == 2'h1;
  wire [7:0] v178 = x & y;
  wire [7:0] v179 = v171 ? x : v173 ? y : v178;
  wire [7:0] v180 = v168 + v179;
  wire [31:0] v184 = {31'h0, x[7]};
  wire [31:0] v185 = 32'h0 + v184;
  wire [31:0] v188 = {31'h0, x[6]};
  wire [31:0] v189 = v185 + v188;
  wire [31:0] v192 = {31'h0, x[5]};
  wire [31:0] v193 = v189 + v192;
  wire [31:0] v196 = {31'h0, x[4]};
  wire [31:0] v197 = v193 + v196;
  wire [31:0] v200 = {31'h0, x[3]};
  wire [31:0] v201 = v197 + v200;
  wire [31:0] v204 = {31'h0, x[2]};
  wire [31:0] v205 = v201 + v204;
  wire [31:0] v208 = {31'h0, x[1]};
  wire [31:0] v209 = v205 + v208;
  wire [31:0] v212 = {31'h0, x[0]};
  wire [31:0] v213 = v209 + v212;
  wire [7:0] v214 = v213[7:0];
  wire [31:0] v218 = {31'h0, y[7]};
  wire [31:0] v219 = 32'h0 + v218;
  wire [31:0] v222 = {31'h0, y[6]};
  wire [31:0] v223 = v219 + v222;
  wire [31:0] v226 = {31'h0, y[5]};
  wire [31:0] v227 = v223 + v226;
  wire [31:0] v230 = {31'h0, y[4]};
  wire [31:0] v231 = v227 + v230;
  wire [31:0] v234 = {31'h0, y[3]};
  wire [31:0] v235 = v231 + v234;
  wire [31:0] v238 = {31'h0, y[2]};
  wire [31:0] v239 = v235 + v238;
  wire [31:0] v242 = {31'h0, y[1]};
  wire [31:0] v243 = v239 + v242;
  wire [31:0] v246 = {31'h0, y[0]};
  wire [31:0] v247 = v243 + v246;
  wire v249 = $signed(32'h4) < $signed(v247);
  wire [7:0] v251 = v249 ? 8'hff : v214;
  wire [7:0] v255 = x + 8'h0;
  wire [3:0] v257 = v255[7:4];
  wire [3:0] v258 = ~v257;
  wire [3:0] v259 = v255[7:4];
  wire [3:0] v260 = v255[3:0];
  wire [3:0] v261 = y[0] ? v258 : v260;
  wire [7:0] v262 = {v259, v261};
  wire [7:0] v263 = 8'h0 ^ v262;
  wire [7:0] v266 = x + 8'h1;
  wire [3:0] v268 = v266[7:4];
  wire [3:0] v269 = ~v268;
  wire [3:0] v270 = v266[7:4];
  wire [3:0] v271 = v266[3:0];
  wire [3:0] v272 = y[1] ? v269 : v271;
  wire [7:0] v273 = {v270, v272};
  wire [7:0] v274 = v263 ^ v273;
  wire [7:0] v277 = x + 8'h2;
  wire [3:0] v279 = v277[7:4];
  wire [3:0] v280 = ~v279;
  wire [3:0] v281 = v277[7:4];
  wire [3:0] v282 = v277[3:0];
  wire [3:0] v283 = y[2] ? v280 : v282;
  wire [7:0] v284 = {v281, v283};
  wire [7:0] v285 = v274 ^ v284;
  wire [7:0] v288 = x + 8'h3;
  wire [3:0] v290 = v288[7:4];
  wire [3:0] v291 = ~v290;
  wire [3:0] v292 = v288[7:4];
  wire [3:0] v293 = v288[3:0];
  wire [3:0] v294 = y[3] ? v291 : v293;
  wire [7:0] v295 = {v292, v294};
  wire [7:0] v296 = v285 ^ v295;
  wire [7:0] v299 = x ^ 8'hf;
  wire [7:0] v303 = y ^ 8'hf;
  wire [7:0] v304 = v299 + v303;
  wire [7:0] v305 = a ? v304 : v299;
  wire [7:0] v309 = {4'h0, x[3:0]};
  wire [7:0] v316 = a ? x : y;
  wire [7:0] v317 = b ? y : x;
  wire [7:0] v318 = b ? v316 : y;
  wire [31:0] v322 = {24'h0, x};
  wire v324 = v322 == 32'h0;
  wire [7:0] v325 = 8'h1 + x;
  wire [7:0] v326 = v324 ? 8'h1 : v325;
  wire [7:0] v328 = v326 + 8'h2;
  wire [7:0] v329 = {2'h0, x[7:4], 2'h0};
  wire [5:0] v332 = {{2{s[3]}}, s};
  wire [31:0] v333 = {{26{s[3]}}, v332};
  wire [31:0] v335 = v333 - 32'h1;
  wire [5:0] v336 = v335[5:0];
  wire v337 = v335[5];
  wire [7:0] v338 = {{2{v337}}, v336};
  wire [7:0] v343 = {registered[6:0], 1'h0};
  wire [7:0] v347 = registered[7] ? 8'h1b : 8'h0;
  wire [7:0] v348 = v343 ^ v347;
  wire [7:0] v350 = v348 ^ x;
  wire v355 = y == 8'hff;
  wire [7:0] v359 = y[0] ? 8'h0 : 8'h1;
  wire v360 = y[0] | v355;
  wire [7:0] v363 = y[1] ? 8'h1 : v359;
  wire v364 = y[1] | v360;
  wire [7:0] v367 = y[2] ? 8'h2 : v363;
  wire v368 = y[2] | v364;
  wire [7:0] v371 = y[3] ? 8'h3 : v367;
  wire v372 = y[3] | v368;
  wire [7:0] v375 = y[4] ? 8'h4 : v371;
  wire v376 = y[4] | v372;
  wire [7:0] v379 = y[5] ? 8'h5 : v375;
  wire v380 = y[5] | v376;
  wire [7:0] v383 = y[5] ? v379 : 8'h40;
  wire v384 = ~y[5];
  wire v385 = v384 | v380;
  wire [7:0] v388 = y[6] ? 8'h6 : v383;
  wire v389 = y[6] | v385;
  wire [7:0] v392 = y[7] ? 8'h7 : v388;
  wire v393 = y[7] | v389;
  wire [7:0] v395 = y[7] ? v392 : 8'h80;
  wire v396 = ~y[7];
  wire v397 = v396 | v393;
  wire [7:0] v398 = y[6] ? v388 : v395;
  wire v399 = y[6] ? v389 : v397;
  wire [7:0] v400 = v384 ? v383 : v398;
  wire v401 = v384 ? v385 : v399;
  wire [7:0] v402 = y[5] ? v379 : v400;
  wire v403 = y[5] ? v380 : v401;
  wire [7:0] v404 = y[4] ? v375 : v402;
  wire v405 = y[4] ? v376 : v403;
  wire [7:0] v406 = y[3] ? v371 : v404;
  wire v407 = y[3] ? v372 : v405;
  wire [7:0] v408 = y[2] ? v367 : v406;
  wire v409 = y[2] ? v368 : v407;
  wire [7:0] v410 = y[1] ? v363 : v408;
  wire v411 = y[1] ? v364 : v409;
  wire [7:0] v412 = y[0] ? v359 : v410;
  wire v413 = y[0] ? v360 : v411;
  wire [7:0] v414 = v355 ? 8'h1 : v412;
  wire v415 = v355 | v413;
  wire [7:0] v416 = v415 ? v414 : 8'bx;
  wire [3:0] v417 = v416[3:0];
  wire [3:0] v418 = v350[7:4];
  wire [3:0] v419 = v350[3:0];
  wire [3:0] v420 = b ? v417 : v419;
  wire v421 = b | a;
  wire [7:0] v424 = {x[6:0], 1'h0};
  wire [7:0] v428 = x[7] ? 8'h1b : 8'h0;
  wire [7:0] v429 = v424 ^ v428;
  assign assigned = v24;
  assign outside = v51;
  assign defaulted = v56;
  assign packed_o = v61;
  assign raised = v85;
  assign early = v150;
  assign named = v157;
  assign chosen = v180;
  assign ones = v251;
  assign looped = v296;
  assign seen = v305;
  assign shared = y;
  assign high = v329;
  assign low = v309;
  assign swapped_x = v317;
  assign swapped_y = v318;
  assign stepped = v328;
  assign extended = v338;
  reg [3:0] r18;
  always @(posedge clk)
    if (v421) r18 <= v420;
  assign registered[3:0] = r18;
  reg [3:0] r19;
  always @(posedge clk)
    if (a) r19 <= v418;
  assign registered[7:4] = r19;
  leaf u_leaf (
    .v(v429),
    .o(connected)
  );
endmodule

module leaf (
  input wire [7:0] v,
  output wire [7:0] o
);
  wire [7:0] v1 = ~v;
  wire [7:0] v3 = v1 >> 8'h0;
  wire [3:0] v4 = v3[3:0];
  wire [7:0] v6 = ~v;
  wire [7:0] v8 = v6 >> 8'h4;
  wire [3:0] v9 = v8[3:0];
  assign o[3:0] = v4;
  assign o[7:4] = v9;
endmodule
