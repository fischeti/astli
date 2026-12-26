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
  wire [6:0] v28 = a ? 7'h55 : 7'h0;
  wire [7:0] v29 = {a, v28};
  wire [6:0] v33 = b ? x[6:0] : 7'h0;
  wire [7:0] v34 = {b, v33};
  wire [63:0] v35 = 64'h500000003;
  wire [6:0] v37_at = x[0] * 7'd32;
  wire [31:0] v37 = v37_at < 7'd64 ? v35[v37_at[5:0] +: 32] : 32'bx;
  wire [31:0] v39 = v37 - 32'h1;
  wire [31:0] v41 = 32'h1 << v39;
  wire [31:0] v43 = v41 - 32'h1;
  wire [7:0] v44 = v43[7:0];
  wire [31:0] v48 = {29'h0, y[2:0]};
  wire [31:0] v49 = 32'h1 << v48;
  wire [7:0] v50 = v49[7:0];
  wire [7:0] v51 = v44 + v50;
  wire [31:0] v55 = {{28{s[3]}}, s};
  wire [31:0] v56 = 32'h1 << v55;
  wire [7:0] v57 = v56[7:0];
  wire [7:0] v58 = v51 + v57;
  wire v61 = x == 8'hff;
  wire [7:0] v65 = x[0] ? 8'h0 : 8'h1;
  wire v66 = x[0] | v61;
  wire [7:0] v69 = x[1] ? 8'h1 : v65;
  wire v70 = x[1] | v66;
  wire [7:0] v73 = x[2] ? 8'h2 : v69;
  wire v74 = x[2] | v70;
  wire [7:0] v77 = x[3] ? 8'h3 : v73;
  wire v78 = x[3] | v74;
  wire [7:0] v81 = x[4] ? 8'h4 : v77;
  wire v82 = x[4] | v78;
  wire [7:0] v85 = x[5] ? 8'h5 : v81;
  wire v86 = x[5] | v82;
  wire [7:0] v89 = y[5] ? v85 : 8'h40;
  wire v90 = ~y[5];
  wire v91 = v90 | v86;
  wire [7:0] v94 = x[6] ? 8'h6 : v89;
  wire v95 = x[6] | v91;
  wire [7:0] v98 = x[7] ? 8'h7 : v94;
  wire v99 = x[7] | v95;
  wire [7:0] v101 = x[7] ? v98 : 8'h80;
  wire v102 = ~x[7];
  wire v103 = v102 | v99;
  wire [7:0] v104 = x[6] ? v94 : v101;
  wire v105 = x[6] ? v95 : v103;
  wire [7:0] v106 = v90 ? v89 : v104;
  wire v107 = v90 ? v91 : v105;
  wire [7:0] v108 = x[5] ? v85 : v106;
  wire v109 = x[5] ? v86 : v107;
  wire [7:0] v110 = x[4] ? v81 : v108;
  wire v111 = x[4] ? v82 : v109;
  wire [7:0] v112 = x[3] ? v77 : v110;
  wire v113 = x[3] ? v78 : v111;
  wire [7:0] v114 = x[2] ? v73 : v112;
  wire v115 = x[2] ? v74 : v113;
  wire [7:0] v116 = x[1] ? v69 : v114;
  wire v117 = x[1] ? v70 : v115;
  wire [7:0] v118 = x[0] ? v65 : v116;
  wire v119 = x[0] ? v66 : v117;
  wire [7:0] v120 = v61 ? 8'h1 : v118;
  wire v121 = v61 | v119;
  wire [7:0] v123 = v121 ? v120 : 8'bx;
  wire [3:0] v126 = ~x[7:4];
  wire [3:0] v129 = a ? v126 : x[3:0];
  wire [7:0] v130 = {x[7:4], v129};
  wire v133 = x[1:0] == 2'h0;
  wire v135 = x[1:0] == 2'h1;
  wire [7:0] v140 = x & y;
  wire [7:0] v141 = v135 ? y : v140;
  wire [7:0] v142 = v133 ? x : v141;
  wire v145 = y[1:0] == 2'h0;
  wire v147 = y[1:0] == 2'h1;
  wire [7:0] v152 = x & y;
  wire [7:0] v153 = v147 ? y : v152;
  wire [7:0] v154 = v145 ? x : v153;
  wire [7:0] v155 = v142 + v154;
  wire [31:0] v159 = {31'h0, x[7]};
  wire [31:0] v160 = 32'h0 + v159;
  wire [31:0] v163 = {31'h0, x[6]};
  wire [31:0] v164 = v160 + v163;
  wire [31:0] v167 = {31'h0, x[5]};
  wire [31:0] v168 = v164 + v167;
  wire [31:0] v171 = {31'h0, x[4]};
  wire [31:0] v172 = v168 + v171;
  wire [31:0] v175 = {31'h0, x[3]};
  wire [31:0] v176 = v172 + v175;
  wire [31:0] v179 = {31'h0, x[2]};
  wire [31:0] v180 = v176 + v179;
  wire [31:0] v183 = {31'h0, x[1]};
  wire [31:0] v184 = v180 + v183;
  wire [31:0] v187 = {31'h0, x[0]};
  wire [31:0] v188 = v184 + v187;
  wire [7:0] v189 = v188[7:0];
  wire [31:0] v193 = {31'h0, y[7]};
  wire [31:0] v194 = 32'h0 + v193;
  wire [31:0] v197 = {31'h0, y[6]};
  wire [31:0] v198 = v194 + v197;
  wire [31:0] v201 = {31'h0, y[5]};
  wire [31:0] v202 = v198 + v201;
  wire [31:0] v205 = {31'h0, y[4]};
  wire [31:0] v206 = v202 + v205;
  wire [31:0] v209 = {31'h0, y[3]};
  wire [31:0] v210 = v206 + v209;
  wire [31:0] v213 = {31'h0, y[2]};
  wire [31:0] v214 = v210 + v213;
  wire [31:0] v217 = {31'h0, y[1]};
  wire [31:0] v218 = v214 + v217;
  wire [31:0] v221 = {31'h0, y[0]};
  wire [31:0] v222 = v218 + v221;
  wire v224 = $signed(32'h4) < $signed(v222);
  wire [7:0] v226 = v224 ? 8'hff : v189;
  wire [7:0] v230 = x + 8'h0;
  wire [3:0] v232 = v230[7:4];
  wire [3:0] v233 = ~v232;
  wire [3:0] v234 = v230[7:4];
  wire [3:0] v235 = v230[3:0];
  wire [3:0] v236 = y[0] ? v233 : v235;
  wire [7:0] v237 = {v234, v236};
  wire [7:0] v238 = 8'h0 ^ v237;
  wire [7:0] v241 = x + 8'h1;
  wire [3:0] v243 = v241[7:4];
  wire [3:0] v244 = ~v243;
  wire [3:0] v245 = v241[7:4];
  wire [3:0] v246 = v241[3:0];
  wire [3:0] v247 = y[1] ? v244 : v246;
  wire [7:0] v248 = {v245, v247};
  wire [7:0] v249 = v238 ^ v248;
  wire [7:0] v252 = x + 8'h2;
  wire [3:0] v254 = v252[7:4];
  wire [3:0] v255 = ~v254;
  wire [3:0] v256 = v252[7:4];
  wire [3:0] v257 = v252[3:0];
  wire [3:0] v258 = y[2] ? v255 : v257;
  wire [7:0] v259 = {v256, v258};
  wire [7:0] v260 = v249 ^ v259;
  wire [7:0] v263 = x + 8'h3;
  wire [3:0] v265 = v263[7:4];
  wire [3:0] v266 = ~v265;
  wire [3:0] v267 = v263[7:4];
  wire [3:0] v268 = v263[3:0];
  wire [3:0] v269 = y[3] ? v266 : v268;
  wire [7:0] v270 = {v267, v269};
  wire [7:0] v271 = v260 ^ v270;
  wire [7:0] v274 = x ^ 8'hf;
  wire [7:0] v278 = y ^ 8'hf;
  wire [7:0] v279 = v274 + v278;
  wire [7:0] v280 = a ? v279 : v274;
  wire [7:0] v284 = {4'h0, x[3:0]};
  wire [7:0] v291 = a ? x : y;
  wire [7:0] v292 = b ? y : x;
  wire [7:0] v293 = b ? v291 : y;
  wire [31:0] v297 = {24'h0, x};
  wire v299 = v297 == 32'h0;
  wire [7:0] v300 = 8'h1 + x;
  wire [7:0] v301 = v299 ? 8'h1 : v300;
  wire [7:0] v303 = v301 + 8'h2;
  wire [7:0] v304 = {2'h0, x[7:4], 2'h0};
  wire [5:0] v307 = {{2{s[3]}}, s};
  wire [31:0] v308 = {{26{s[3]}}, v307};
  wire [31:0] v310 = v308 - 32'h1;
  wire [5:0] v311 = v310[5:0];
  wire v312 = v310[5];
  wire [7:0] v313 = {{2{v312}}, v311};
  wire [7:0] v318 = {registered[6:0], 1'h0};
  wire [7:0] v322 = registered[7] ? 8'h1b : 8'h0;
  wire [7:0] v323 = v318 ^ v322;
  wire [7:0] v325 = v323 ^ x;
  wire v329 = y == 8'hff;
  wire [7:0] v333 = y[0] ? 8'h0 : 8'h1;
  wire v334 = y[0] | v329;
  wire [7:0] v337 = y[1] ? 8'h1 : v333;
  wire v338 = y[1] | v334;
  wire [7:0] v341 = y[2] ? 8'h2 : v337;
  wire v342 = y[2] | v338;
  wire [7:0] v345 = y[3] ? 8'h3 : v341;
  wire v346 = y[3] | v342;
  wire [7:0] v349 = y[4] ? 8'h4 : v345;
  wire v350 = y[4] | v346;
  wire [7:0] v353 = y[5] ? 8'h5 : v349;
  wire v354 = y[5] | v350;
  wire [7:0] v357 = y[5] ? v353 : 8'h40;
  wire v358 = ~y[5];
  wire v359 = v358 | v354;
  wire [7:0] v362 = y[6] ? 8'h6 : v357;
  wire v363 = y[6] | v359;
  wire [7:0] v366 = y[7] ? 8'h7 : v362;
  wire v367 = y[7] | v363;
  wire [7:0] v369 = y[7] ? v366 : 8'h80;
  wire v370 = ~y[7];
  wire v371 = v370 | v367;
  wire [7:0] v372 = y[6] ? v362 : v369;
  wire v373 = y[6] ? v363 : v371;
  wire [7:0] v374 = v358 ? v357 : v372;
  wire v375 = v358 ? v359 : v373;
  wire [7:0] v376 = y[5] ? v353 : v374;
  wire v377 = y[5] ? v354 : v375;
  wire [7:0] v378 = y[4] ? v349 : v376;
  wire v379 = y[4] ? v350 : v377;
  wire [7:0] v380 = y[3] ? v345 : v378;
  wire v381 = y[3] ? v346 : v379;
  wire [7:0] v382 = y[2] ? v341 : v380;
  wire v383 = y[2] ? v342 : v381;
  wire [7:0] v384 = y[1] ? v337 : v382;
  wire v385 = y[1] ? v338 : v383;
  wire [7:0] v386 = y[0] ? v333 : v384;
  wire v387 = y[0] ? v334 : v385;
  wire [7:0] v388 = v329 ? 8'h1 : v386;
  wire v389 = v329 | v387;
  wire [7:0] v391 = v389 ? v388 : 8'bx;
  wire [3:0] v392 = v391[3:0];
  wire [3:0] v393 = v325[7:4];
  wire [3:0] v394 = v325[3:0];
  wire [3:0] v395 = b ? v392 : v394;
  wire v396 = b | a;
  wire [7:0] v399 = {x[6:0], 1'h0};
  wire [7:0] v403 = x[7] ? 8'h1b : 8'h0;
  wire [7:0] v404 = v399 ^ v403;
  assign assigned = v24;
  assign defaulted = v29;
  assign packed_o = v34;
  assign raised = v58;
  assign early = v123;
  assign named = v130;
  assign chosen = v155;
  assign ones = v226;
  assign looped = v271;
  assign seen = v280;
  assign shared = y;
  assign high = v304;
  assign low = v284;
  assign swapped_x = v292;
  assign swapped_y = v293;
  assign stepped = v303;
  assign extended = v313;
  reg [3:0] r17;
  always @(posedge clk)
    if (v396) r17 <= v395;
  assign registered[3:0] = r17;
  reg [3:0] r18;
  always @(posedge clk)
    if (a) r18 <= v393;
  assign registered[7:4] = r18;
  leaf u_leaf (
    .v(v404),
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
