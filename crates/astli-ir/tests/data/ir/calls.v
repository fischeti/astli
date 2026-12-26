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
  wire [7:0] v168 = v162 ? y : v167;
  wire [7:0] v169 = v160 ? x : v168;
  wire v172 = y[1:0] == 2'h0;
  wire v174 = y[1:0] == 2'h1;
  wire [7:0] v179 = x & y;
  wire [7:0] v180 = v174 ? y : v179;
  wire [7:0] v181 = v172 ? x : v180;
  wire [7:0] v182 = v169 + v181;
  wire [31:0] v186 = {31'h0, x[7]};
  wire [31:0] v187 = 32'h0 + v186;
  wire [31:0] v190 = {31'h0, x[6]};
  wire [31:0] v191 = v187 + v190;
  wire [31:0] v194 = {31'h0, x[5]};
  wire [31:0] v195 = v191 + v194;
  wire [31:0] v198 = {31'h0, x[4]};
  wire [31:0] v199 = v195 + v198;
  wire [31:0] v202 = {31'h0, x[3]};
  wire [31:0] v203 = v199 + v202;
  wire [31:0] v206 = {31'h0, x[2]};
  wire [31:0] v207 = v203 + v206;
  wire [31:0] v210 = {31'h0, x[1]};
  wire [31:0] v211 = v207 + v210;
  wire [31:0] v214 = {31'h0, x[0]};
  wire [31:0] v215 = v211 + v214;
  wire [7:0] v216 = v215[7:0];
  wire [31:0] v220 = {31'h0, y[7]};
  wire [31:0] v221 = 32'h0 + v220;
  wire [31:0] v224 = {31'h0, y[6]};
  wire [31:0] v225 = v221 + v224;
  wire [31:0] v228 = {31'h0, y[5]};
  wire [31:0] v229 = v225 + v228;
  wire [31:0] v232 = {31'h0, y[4]};
  wire [31:0] v233 = v229 + v232;
  wire [31:0] v236 = {31'h0, y[3]};
  wire [31:0] v237 = v233 + v236;
  wire [31:0] v240 = {31'h0, y[2]};
  wire [31:0] v241 = v237 + v240;
  wire [31:0] v244 = {31'h0, y[1]};
  wire [31:0] v245 = v241 + v244;
  wire [31:0] v248 = {31'h0, y[0]};
  wire [31:0] v249 = v245 + v248;
  wire v251 = $signed(32'h4) < $signed(v249);
  wire [7:0] v253 = v251 ? 8'hff : v216;
  wire [7:0] v257 = x + 8'h0;
  wire [3:0] v259 = v257[7:4];
  wire [3:0] v260 = ~v259;
  wire [3:0] v261 = v257[7:4];
  wire [3:0] v262 = v257[3:0];
  wire [3:0] v263 = y[0] ? v260 : v262;
  wire [7:0] v264 = {v261, v263};
  wire [7:0] v265 = 8'h0 ^ v264;
  wire [7:0] v268 = x + 8'h1;
  wire [3:0] v270 = v268[7:4];
  wire [3:0] v271 = ~v270;
  wire [3:0] v272 = v268[7:4];
  wire [3:0] v273 = v268[3:0];
  wire [3:0] v274 = y[1] ? v271 : v273;
  wire [7:0] v275 = {v272, v274};
  wire [7:0] v276 = v265 ^ v275;
  wire [7:0] v279 = x + 8'h2;
  wire [3:0] v281 = v279[7:4];
  wire [3:0] v282 = ~v281;
  wire [3:0] v283 = v279[7:4];
  wire [3:0] v284 = v279[3:0];
  wire [3:0] v285 = y[2] ? v282 : v284;
  wire [7:0] v286 = {v283, v285};
  wire [7:0] v287 = v276 ^ v286;
  wire [7:0] v290 = x + 8'h3;
  wire [3:0] v292 = v290[7:4];
  wire [3:0] v293 = ~v292;
  wire [3:0] v294 = v290[7:4];
  wire [3:0] v295 = v290[3:0];
  wire [3:0] v296 = y[3] ? v293 : v295;
  wire [7:0] v297 = {v294, v296};
  wire [7:0] v298 = v287 ^ v297;
  wire [7:0] v301 = x ^ 8'hf;
  wire [7:0] v305 = y ^ 8'hf;
  wire [7:0] v306 = v301 + v305;
  wire [7:0] v307 = a ? v306 : v301;
  wire [7:0] v311 = {4'h0, x[3:0]};
  wire [7:0] v318 = a ? x : y;
  wire [7:0] v319 = b ? y : x;
  wire [7:0] v320 = b ? v318 : y;
  wire [31:0] v324 = {24'h0, x};
  wire v326 = v324 == 32'h0;
  wire [7:0] v327 = 8'h1 + x;
  wire [7:0] v328 = v326 ? 8'h1 : v327;
  wire [7:0] v330 = v328 + 8'h2;
  wire [7:0] v331 = {2'h0, x[7:4], 2'h0};
  wire [5:0] v334 = {{2{s[3]}}, s};
  wire [31:0] v335 = {{26{s[3]}}, v334};
  wire [31:0] v337 = v335 - 32'h1;
  wire [5:0] v338 = v337[5:0];
  wire v339 = v337[5];
  wire [7:0] v340 = {{2{v339}}, v338};
  wire [7:0] v345 = {registered[6:0], 1'h0};
  wire [7:0] v349 = registered[7] ? 8'h1b : 8'h0;
  wire [7:0] v350 = v345 ^ v349;
  wire [7:0] v352 = v350 ^ x;
  wire v356 = y == 8'hff;
  wire [7:0] v360 = y[0] ? 8'h0 : 8'h1;
  wire v361 = y[0] | v356;
  wire [7:0] v364 = y[1] ? 8'h1 : v360;
  wire v365 = y[1] | v361;
  wire [7:0] v368 = y[2] ? 8'h2 : v364;
  wire v369 = y[2] | v365;
  wire [7:0] v372 = y[3] ? 8'h3 : v368;
  wire v373 = y[3] | v369;
  wire [7:0] v376 = y[4] ? 8'h4 : v372;
  wire v377 = y[4] | v373;
  wire [7:0] v380 = y[5] ? 8'h5 : v376;
  wire v381 = y[5] | v377;
  wire [7:0] v384 = y[5] ? v380 : 8'h40;
  wire v385 = ~y[5];
  wire v386 = v385 | v381;
  wire [7:0] v389 = y[6] ? 8'h6 : v384;
  wire v390 = y[6] | v386;
  wire [7:0] v393 = y[7] ? 8'h7 : v389;
  wire v394 = y[7] | v390;
  wire [7:0] v396 = y[7] ? v393 : 8'h80;
  wire v397 = ~y[7];
  wire v398 = v397 | v394;
  wire [7:0] v399 = y[6] ? v389 : v396;
  wire v400 = y[6] ? v390 : v398;
  wire [7:0] v401 = v385 ? v384 : v399;
  wire v402 = v385 ? v386 : v400;
  wire [7:0] v403 = y[5] ? v380 : v401;
  wire v404 = y[5] ? v381 : v402;
  wire [7:0] v405 = y[4] ? v376 : v403;
  wire v406 = y[4] ? v377 : v404;
  wire [7:0] v407 = y[3] ? v372 : v405;
  wire v408 = y[3] ? v373 : v406;
  wire [7:0] v409 = y[2] ? v368 : v407;
  wire v410 = y[2] ? v369 : v408;
  wire [7:0] v411 = y[1] ? v364 : v409;
  wire v412 = y[1] ? v365 : v410;
  wire [7:0] v413 = y[0] ? v360 : v411;
  wire v414 = y[0] ? v361 : v412;
  wire [7:0] v415 = v356 ? 8'h1 : v413;
  wire v416 = v356 | v414;
  wire [7:0] v418 = v416 ? v415 : 8'bx;
  wire [3:0] v419 = v418[3:0];
  wire [3:0] v420 = v352[7:4];
  wire [3:0] v421 = v352[3:0];
  wire [3:0] v422 = b ? v419 : v421;
  wire v423 = b | a;
  wire [7:0] v426 = {x[6:0], 1'h0};
  wire [7:0] v430 = x[7] ? 8'h1b : 8'h0;
  wire [7:0] v431 = v426 ^ v430;
  assign assigned = v24;
  assign outside = v51;
  assign defaulted = v56;
  assign packed_o = v61;
  assign raised = v85;
  assign early = v150;
  assign named = v157;
  assign chosen = v182;
  assign ones = v253;
  assign looped = v298;
  assign seen = v307;
  assign shared = y;
  assign high = v331;
  assign low = v311;
  assign swapped_x = v319;
  assign swapped_y = v320;
  assign stepped = v330;
  assign extended = v340;
  reg [3:0] r18;
  always @(posedge clk)
    if (v423) r18 <= v422;
  assign registered[3:0] = r18;
  reg [3:0] r19;
  always @(posedge clk)
    if (a) r19 <= v420;
  assign registered[7:4] = r19;
  leaf u_leaf (
    .v(v431),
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
