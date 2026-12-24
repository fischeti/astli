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
  wire [5:0] v38 = {5'h0, x[0]};
  wire [5:0] v40 = v38 * 6'h20;
  wire [31:0] v41 = v35[v40 +: 32];
  wire [31:0] v43 = v41 - 32'h1;
  wire [31:0] v45 = 32'h1 << v43;
  wire [31:0] v47 = v45 - 32'h1;
  wire [7:0] v48 = v47[7:0];
  wire [31:0] v52 = {29'h0, y[2:0]};
  wire [31:0] v53 = 32'h1 << v52;
  wire [7:0] v54 = v53[7:0];
  wire [7:0] v55 = v48 + v54;
  wire [31:0] v59 = {{28{s[3]}}, s};
  wire [31:0] v60 = 32'h1 << v59;
  wire [7:0] v61 = v60[7:0];
  wire [7:0] v62 = v55 + v61;
  wire v65 = x == 8'hff;
  wire [7:0] v69 = x[0] ? 8'h0 : 8'h1;
  wire v70 = x[0] | v65;
  wire [7:0] v73 = x[1] ? 8'h1 : v69;
  wire v74 = x[1] | v70;
  wire [7:0] v77 = x[2] ? 8'h2 : v73;
  wire v78 = x[2] | v74;
  wire [7:0] v81 = x[3] ? 8'h3 : v77;
  wire v82 = x[3] | v78;
  wire [7:0] v85 = x[4] ? 8'h4 : v81;
  wire v86 = x[4] | v82;
  wire [7:0] v89 = x[5] ? 8'h5 : v85;
  wire v90 = x[5] | v86;
  wire [7:0] v93 = y[5] ? v89 : 8'h40;
  wire v94 = ~y[5];
  wire v95 = v94 | v90;
  wire [7:0] v98 = x[6] ? 8'h6 : v93;
  wire v99 = x[6] | v95;
  wire [7:0] v102 = x[7] ? 8'h7 : v98;
  wire v103 = x[7] | v99;
  wire [7:0] v105 = x[7] ? v102 : 8'h80;
  wire v106 = ~x[7];
  wire v107 = v106 | v103;
  wire [7:0] v108 = x[6] ? v98 : v105;
  wire v109 = x[6] ? v99 : v107;
  wire [7:0] v110 = v94 ? v93 : v108;
  wire v111 = v94 ? v95 : v109;
  wire [7:0] v112 = x[5] ? v89 : v110;
  wire v113 = x[5] ? v90 : v111;
  wire [7:0] v114 = x[4] ? v85 : v112;
  wire v115 = x[4] ? v86 : v113;
  wire [7:0] v116 = x[3] ? v81 : v114;
  wire v117 = x[3] ? v82 : v115;
  wire [7:0] v118 = x[2] ? v77 : v116;
  wire v119 = x[2] ? v78 : v117;
  wire [7:0] v120 = x[1] ? v73 : v118;
  wire v121 = x[1] ? v74 : v119;
  wire [7:0] v122 = x[0] ? v69 : v120;
  wire v123 = x[0] ? v70 : v121;
  wire [7:0] v124 = v65 ? 8'h1 : v122;
  wire v125 = v65 | v123;
  wire [7:0] v127 = v125 ? v124 : 8'bx;
  wire [3:0] v130 = ~x[7:4];
  wire [3:0] v133 = a ? v130 : x[3:0];
  wire [7:0] v134 = {x[7:4], v133};
  wire v137 = x[1:0] == 2'h0;
  wire v139 = x[1:0] == 2'h1;
  wire [7:0] v144 = x & y;
  wire [7:0] v145 = v139 ? y : v144;
  wire [7:0] v146 = v137 ? x : v145;
  wire v149 = y[1:0] == 2'h0;
  wire v151 = y[1:0] == 2'h1;
  wire [7:0] v156 = x & y;
  wire [7:0] v157 = v151 ? y : v156;
  wire [7:0] v158 = v149 ? x : v157;
  wire [7:0] v159 = v146 + v158;
  wire [31:0] v163 = {31'h0, x[7]};
  wire [31:0] v164 = 32'h0 + v163;
  wire [31:0] v167 = {31'h0, x[6]};
  wire [31:0] v168 = v164 + v167;
  wire [31:0] v171 = {31'h0, x[5]};
  wire [31:0] v172 = v168 + v171;
  wire [31:0] v175 = {31'h0, x[4]};
  wire [31:0] v176 = v172 + v175;
  wire [31:0] v179 = {31'h0, x[3]};
  wire [31:0] v180 = v176 + v179;
  wire [31:0] v183 = {31'h0, x[2]};
  wire [31:0] v184 = v180 + v183;
  wire [31:0] v187 = {31'h0, x[1]};
  wire [31:0] v188 = v184 + v187;
  wire [31:0] v191 = {31'h0, x[0]};
  wire [31:0] v192 = v188 + v191;
  wire [7:0] v193 = v192[7:0];
  wire [31:0] v197 = {31'h0, y[7]};
  wire [31:0] v198 = 32'h0 + v197;
  wire [31:0] v201 = {31'h0, y[6]};
  wire [31:0] v202 = v198 + v201;
  wire [31:0] v205 = {31'h0, y[5]};
  wire [31:0] v206 = v202 + v205;
  wire [31:0] v209 = {31'h0, y[4]};
  wire [31:0] v210 = v206 + v209;
  wire [31:0] v213 = {31'h0, y[3]};
  wire [31:0] v214 = v210 + v213;
  wire [31:0] v217 = {31'h0, y[2]};
  wire [31:0] v218 = v214 + v217;
  wire [31:0] v221 = {31'h0, y[1]};
  wire [31:0] v222 = v218 + v221;
  wire [31:0] v225 = {31'h0, y[0]};
  wire [31:0] v226 = v222 + v225;
  wire v228 = $signed(32'h4) < $signed(v226);
  wire [7:0] v230 = v228 ? 8'hff : v193;
  wire [7:0] v234 = x + 8'h0;
  wire [3:0] v236 = v234[7:4];
  wire [3:0] v237 = ~v236;
  wire [3:0] v238 = v234[7:4];
  wire [3:0] v239 = v234[3:0];
  wire [3:0] v240 = y[0] ? v237 : v239;
  wire [7:0] v241 = {v238, v240};
  wire [7:0] v242 = 8'h0 ^ v241;
  wire [7:0] v245 = x + 8'h1;
  wire [3:0] v247 = v245[7:4];
  wire [3:0] v248 = ~v247;
  wire [3:0] v249 = v245[7:4];
  wire [3:0] v250 = v245[3:0];
  wire [3:0] v251 = y[1] ? v248 : v250;
  wire [7:0] v252 = {v249, v251};
  wire [7:0] v253 = v242 ^ v252;
  wire [7:0] v256 = x + 8'h2;
  wire [3:0] v258 = v256[7:4];
  wire [3:0] v259 = ~v258;
  wire [3:0] v260 = v256[7:4];
  wire [3:0] v261 = v256[3:0];
  wire [3:0] v262 = y[2] ? v259 : v261;
  wire [7:0] v263 = {v260, v262};
  wire [7:0] v264 = v253 ^ v263;
  wire [7:0] v267 = x + 8'h3;
  wire [3:0] v269 = v267[7:4];
  wire [3:0] v270 = ~v269;
  wire [3:0] v271 = v267[7:4];
  wire [3:0] v272 = v267[3:0];
  wire [3:0] v273 = y[3] ? v270 : v272;
  wire [7:0] v274 = {v271, v273};
  wire [7:0] v275 = v264 ^ v274;
  wire [7:0] v278 = x ^ 8'hf;
  wire [7:0] v282 = y ^ 8'hf;
  wire [7:0] v283 = v278 + v282;
  wire [7:0] v284 = a ? v283 : v278;
  wire [7:0] v288 = {4'h0, x[3:0]};
  wire [7:0] v295 = a ? x : y;
  wire [7:0] v296 = b ? y : x;
  wire [7:0] v297 = b ? v295 : y;
  wire [31:0] v301 = {24'h0, x};
  wire v303 = v301 == 32'h0;
  wire [7:0] v304 = 8'h1 + x;
  wire [7:0] v305 = v303 ? 8'h1 : v304;
  wire [7:0] v307 = v305 + 8'h2;
  wire [7:0] v308 = {2'h0, x[7:4], 2'h0};
  wire [5:0] v311 = {{2{s[3]}}, s};
  wire [31:0] v312 = {{26{s[3]}}, v311};
  wire [31:0] v314 = v312 - 32'h1;
  wire [5:0] v315 = v314[5:0];
  wire v316 = v314[5];
  wire [7:0] v317 = {{2{v316}}, v315};
  wire [7:0] v322 = {registered[6:0], 1'h0};
  wire [7:0] v326 = registered[7] ? 8'h1b : 8'h0;
  wire [7:0] v327 = v322 ^ v326;
  wire [7:0] v329 = v327 ^ x;
  wire v333 = y == 8'hff;
  wire [7:0] v337 = y[0] ? 8'h0 : 8'h1;
  wire v338 = y[0] | v333;
  wire [7:0] v341 = y[1] ? 8'h1 : v337;
  wire v342 = y[1] | v338;
  wire [7:0] v345 = y[2] ? 8'h2 : v341;
  wire v346 = y[2] | v342;
  wire [7:0] v349 = y[3] ? 8'h3 : v345;
  wire v350 = y[3] | v346;
  wire [7:0] v353 = y[4] ? 8'h4 : v349;
  wire v354 = y[4] | v350;
  wire [7:0] v357 = y[5] ? 8'h5 : v353;
  wire v358 = y[5] | v354;
  wire [7:0] v361 = y[5] ? v357 : 8'h40;
  wire v362 = ~y[5];
  wire v363 = v362 | v358;
  wire [7:0] v366 = y[6] ? 8'h6 : v361;
  wire v367 = y[6] | v363;
  wire [7:0] v370 = y[7] ? 8'h7 : v366;
  wire v371 = y[7] | v367;
  wire [7:0] v373 = y[7] ? v370 : 8'h80;
  wire v374 = ~y[7];
  wire v375 = v374 | v371;
  wire [7:0] v376 = y[6] ? v366 : v373;
  wire v377 = y[6] ? v367 : v375;
  wire [7:0] v378 = v362 ? v361 : v376;
  wire v379 = v362 ? v363 : v377;
  wire [7:0] v380 = y[5] ? v357 : v378;
  wire v381 = y[5] ? v358 : v379;
  wire [7:0] v382 = y[4] ? v353 : v380;
  wire v383 = y[4] ? v354 : v381;
  wire [7:0] v384 = y[3] ? v349 : v382;
  wire v385 = y[3] ? v350 : v383;
  wire [7:0] v386 = y[2] ? v345 : v384;
  wire v387 = y[2] ? v346 : v385;
  wire [7:0] v388 = y[1] ? v341 : v386;
  wire v389 = y[1] ? v342 : v387;
  wire [7:0] v390 = y[0] ? v337 : v388;
  wire v391 = y[0] ? v338 : v389;
  wire [7:0] v392 = v333 ? 8'h1 : v390;
  wire v393 = v333 | v391;
  wire [7:0] v395 = v393 ? v392 : 8'bx;
  wire [3:0] v396 = v395[3:0];
  wire [3:0] v397 = v329[7:4];
  wire [3:0] v398 = v329[3:0];
  wire [3:0] v399 = b ? v396 : v398;
  wire v400 = b | a;
  wire [7:0] v403 = {x[6:0], 1'h0};
  wire [7:0] v407 = x[7] ? 8'h1b : 8'h0;
  wire [7:0] v408 = v403 ^ v407;
  assign assigned = v24;
  assign defaulted = v29;
  assign packed_o = v34;
  assign raised = v62;
  assign early = v127;
  assign named = v134;
  assign chosen = v159;
  assign ones = v230;
  assign looped = v275;
  assign seen = v284;
  assign shared = y;
  assign high = v308;
  assign low = v288;
  assign swapped_x = v296;
  assign swapped_y = v297;
  assign stepped = v307;
  assign extended = v317;
  reg [3:0] r17;
  always @(posedge clk)
    if (v400) r17 <= v399;
  assign registered[3:0] = r17;
  reg [3:0] r18;
  always @(posedge clk)
    if (a) r18 <= v397;
  assign registered[7:4] = r18;
  leaf u_leaf (
    .v(v408),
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
