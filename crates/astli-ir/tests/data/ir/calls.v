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
  wire v88 = x == 8'hff;
  wire [7:0] v92 = x[0] ? 8'h0 : 8'h1;
  wire v93 = x[0] | v88;
  wire [7:0] v96 = x[1] ? 8'h1 : v92;
  wire v97 = x[1] | v93;
  wire [7:0] v100 = x[2] ? 8'h2 : v96;
  wire v101 = x[2] | v97;
  wire [7:0] v104 = x[3] ? 8'h3 : v100;
  wire v105 = x[3] | v101;
  wire [7:0] v108 = x[4] ? 8'h4 : v104;
  wire v109 = x[4] | v105;
  wire [7:0] v112 = x[5] ? 8'h5 : v108;
  wire v113 = x[5] | v109;
  wire [7:0] v116 = y[5] ? v112 : 8'h40;
  wire v117 = ~y[5];
  wire v118 = v117 | v113;
  wire [7:0] v121 = x[6] ? 8'h6 : v116;
  wire v122 = x[6] | v118;
  wire [7:0] v125 = x[7] ? 8'h7 : v121;
  wire v126 = x[7] | v122;
  wire [7:0] v128 = x[7] ? v125 : 8'h80;
  wire v129 = ~x[7];
  wire v130 = v129 | v126;
  wire [7:0] v131 = x[6] ? v121 : v128;
  wire v132 = x[6] ? v122 : v130;
  wire [7:0] v133 = v117 ? v116 : v131;
  wire v134 = v117 ? v118 : v132;
  wire [7:0] v135 = x[5] ? v112 : v133;
  wire v136 = x[5] ? v113 : v134;
  wire [7:0] v137 = x[4] ? v108 : v135;
  wire v138 = x[4] ? v109 : v136;
  wire [7:0] v139 = x[3] ? v104 : v137;
  wire v140 = x[3] ? v105 : v138;
  wire [7:0] v141 = x[2] ? v100 : v139;
  wire v142 = x[2] ? v101 : v140;
  wire [7:0] v143 = x[1] ? v96 : v141;
  wire v144 = x[1] ? v97 : v142;
  wire [7:0] v145 = x[0] ? v92 : v143;
  wire v146 = x[0] ? v93 : v144;
  wire [7:0] v147 = v88 ? 8'h1 : v145;
  wire v148 = v88 | v146;
  wire [7:0] v150 = v148 ? v147 : 8'bx;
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
  wire v354 = y == 8'hff;
  wire [7:0] v358 = y[0] ? 8'h0 : 8'h1;
  wire v359 = y[0] | v354;
  wire [7:0] v362 = y[1] ? 8'h1 : v358;
  wire v363 = y[1] | v359;
  wire [7:0] v366 = y[2] ? 8'h2 : v362;
  wire v367 = y[2] | v363;
  wire [7:0] v370 = y[3] ? 8'h3 : v366;
  wire v371 = y[3] | v367;
  wire [7:0] v374 = y[4] ? 8'h4 : v370;
  wire v375 = y[4] | v371;
  wire [7:0] v378 = y[5] ? 8'h5 : v374;
  wire v379 = y[5] | v375;
  wire [7:0] v382 = y[5] ? v378 : 8'h40;
  wire v383 = ~y[5];
  wire v384 = v383 | v379;
  wire [7:0] v387 = y[6] ? 8'h6 : v382;
  wire v388 = y[6] | v384;
  wire [7:0] v391 = y[7] ? 8'h7 : v387;
  wire v392 = y[7] | v388;
  wire [7:0] v394 = y[7] ? v391 : 8'h80;
  wire v395 = ~y[7];
  wire v396 = v395 | v392;
  wire [7:0] v397 = y[6] ? v387 : v394;
  wire v398 = y[6] ? v388 : v396;
  wire [7:0] v399 = v383 ? v382 : v397;
  wire v400 = v383 ? v384 : v398;
  wire [7:0] v401 = y[5] ? v378 : v399;
  wire v402 = y[5] ? v379 : v400;
  wire [7:0] v403 = y[4] ? v374 : v401;
  wire v404 = y[4] ? v375 : v402;
  wire [7:0] v405 = y[3] ? v370 : v403;
  wire v406 = y[3] ? v371 : v404;
  wire [7:0] v407 = y[2] ? v366 : v405;
  wire v408 = y[2] ? v367 : v406;
  wire [7:0] v409 = y[1] ? v362 : v407;
  wire v410 = y[1] ? v363 : v408;
  wire [7:0] v411 = y[0] ? v358 : v409;
  wire v412 = y[0] ? v359 : v410;
  wire [7:0] v413 = v354 ? 8'h1 : v411;
  wire v414 = v354 | v412;
  wire [7:0] v416 = v414 ? v413 : 8'bx;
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
