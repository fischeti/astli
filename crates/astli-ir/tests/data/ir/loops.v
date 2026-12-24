module top (
  input wire clk,
  input wire rst_n,
  input wire a,
  input wire [7:0] x,
  input wire [7:0] y,
  input wire [31:0] words,
  output wire [7:0] reversed,
  output wire [7:0] first,
  output wire [7:0] last,
  output wire [7:0] odd,
  output wire [7:0] summed,
  output wire [7:0] skipped,
  output wire [7:0] nested,
  output wire [7:0] halved,
  output wire [7:0] repeated,
  output wire [7:0] done,
  output wire [7:0] inner,
  output wire [7:0] bounded,
  output wire [7:0] held,
  output wire [3:0] count,
  output wire [3:0] found,
  output wire [3:0] zeros,
  output wire [31:0] swapped,
  output wire [23:0] table_o
);
  wire [47:0] grid;
  wire [31:0] i;
  wire [7:0] v8 = {x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7]};
  wire [3:0] v12 = x[0] ? 4'h0 : 4'h8;
  wire [3:0] v15 = x[1] ? 4'h1 : v12;
  wire [3:0] v18 = x[2] ? 4'h2 : v15;
  wire [3:0] v21 = x[3] ? 4'h3 : v18;
  wire [3:0] v24 = x[4] ? 4'h4 : v21;
  wire [3:0] v27 = x[5] ? 4'h5 : v24;
  wire [3:0] v30 = x[6] ? 4'h6 : v27;
  wire [3:0] v33 = x[7] ? 4'h7 : v30;
  wire [3:0] v34 = x[6] ? v30 : v33;
  wire [3:0] v35 = x[5] ? v27 : v34;
  wire [3:0] v36 = x[4] ? v24 : v35;
  wire [3:0] v37 = x[3] ? v21 : v36;
  wire [3:0] v38 = x[2] ? v18 : v37;
  wire [3:0] v39 = x[1] ? v15 : v38;
  wire [3:0] v40 = x[0] ? v12 : v39;
  wire [1:0] v48 = {x[0], x[1]};
  wire [2:0] v49 = {v48, x[2]};
  wire [3:0] v50 = {v49, x[3]};
  wire [4:0] v51 = {v50, x[4]};
  wire [5:0] v52 = {v51, x[5]};
  wire [6:0] v53 = {v52, x[6]};
  wire [7:0] v55 = {v53, x[7]};
  wire v58 = y[7] ^ x[3];
  wire v61 = y[5] ^ x[2];
  wire v65 = y[3] ^ x[1];
  wire v69 = y[1] ^ x[0];
  wire [7:0] v72 = {v58, 1'h0, v61, 1'h0, v65, 1'h0, v69, 1'h0};
  wire v80 = x[0] ? 1'h1 : 1'h0;
  wire v82 = y[1] ? 1'h1 : v80;
  wire v84 = y[1] ? 1'h1 : x[1];
  wire v85 = ~y[1];
  wire v86 = v85 & x[0];
  wire v93 = x[2] ? 1'h1 : 1'h0;
  wire v95 = y[3] ? 1'h1 : v93;
  wire v97 = y[3] ? 1'h1 : x[3];
  wire v98 = ~y[3];
  wire v99 = v98 & x[2];
  wire v106 = x[4] ? 1'h1 : 1'h0;
  wire v108 = y[5] ? 1'h1 : v106;
  wire v110 = y[5] ? 1'h1 : x[5];
  wire v111 = ~y[5];
  wire v112 = v111 & x[4];
  wire v119 = x[6] ? 1'h1 : 1'h0;
  wire v121 = y[7] ? 1'h1 : v119;
  wire v123 = y[7] ? 1'h1 : x[7];
  wire v125 = v112 ? 1'h0 : x[7];
  wire v127 = v112 ? 1'h1 : v121;
  wire v129 = v112 ? 1'h1 : v123;
  wire v131 = v99 ? 1'h0 : x[5];
  wire v133 = v99 ? 1'h0 : v125;
  wire v135 = v99 ? 1'h1 : v108;
  wire v137 = v99 ? 1'h1 : v110;
  wire v139 = v99 ? 1'h1 : v127;
  wire v141 = v99 ? 1'h1 : v129;
  wire v144 = v86 ? 1'h0 : x[3];
  wire v147 = v86 ? 1'h0 : v131;
  wire v150 = v86 ? 1'h0 : v133;
  wire v152 = v86 ? 1'h1 : v95;
  wire v154 = v86 ? 1'h1 : v97;
  wire v156 = v86 ? 1'h1 : v135;
  wire v158 = v86 ? 1'h1 : v137;
  wire v160 = v86 ? 1'h1 : v139;
  wire v162 = v86 ? 1'h1 : v141;
  wire [7:0] v163 = {v150, 1'h0, v147, 1'h0, v144, 1'h0, x[1], 1'h0};
  wire [7:0] v164 = {v162, v160, v158, v156, v154, v152, v84, v82};
  wire [3:0] v168 = x[7] ? 4'h1 : 4'h0;
  wire [3:0] v171 = v168 + 4'h1;
  wire [3:0] v172 = x[6] ? v171 : v168;
  wire [3:0] v175 = v172 + 4'h1;
  wire [3:0] v176 = x[5] ? v175 : v172;
  wire [3:0] v179 = v176 + 4'h1;
  wire [3:0] v180 = x[4] ? v179 : v176;
  wire [3:0] v183 = v180 + 4'h1;
  wire [3:0] v184 = x[3] ? v183 : v180;
  wire [3:0] v187 = v184 + 4'h1;
  wire [3:0] v188 = x[2] ? v187 : v184;
  wire [3:0] v191 = v188 + 4'h1;
  wire [3:0] v192 = x[1] ? v191 : v188;
  wire [3:0] v195 = v192 + 4'h1;
  wire [3:0] v196 = x[0] ? v195 : v192;
  wire v199 = 1'h0 ^ words[31];
  wire v202 = 1'h0 ^ words[30];
  wire v205 = 1'h0 ^ words[29];
  wire v208 = 1'h0 ^ words[28];
  wire v211 = 1'h0 ^ words[27];
  wire v214 = 1'h0 ^ words[26];
  wire v217 = 1'h0 ^ words[25];
  wire v220 = 1'h0 ^ words[24];
  wire v222 = v199 ^ words[23];
  wire v224 = v202 ^ words[22];
  wire v226 = v205 ^ words[21];
  wire v228 = v208 ^ words[20];
  wire v230 = v211 ^ words[19];
  wire v232 = v214 ^ words[18];
  wire v234 = v217 ^ words[17];
  wire v236 = v220 ^ words[16];
  wire v238 = v222 ^ words[15];
  wire v240 = v224 ^ words[14];
  wire v242 = v226 ^ words[13];
  wire v244 = v228 ^ words[12];
  wire v246 = v230 ^ words[11];
  wire v248 = v232 ^ words[10];
  wire v250 = v234 ^ words[9];
  wire v252 = v236 ^ words[8];
  wire v254 = v238 ^ words[7];
  wire v256 = v240 ^ words[6];
  wire v258 = v242 ^ words[5];
  wire v260 = v244 ^ words[4];
  wire v262 = v246 ^ words[3];
  wire v264 = v248 ^ words[2];
  wire v266 = v250 ^ words[1];
  wire v268 = v252 ^ words[0];
  wire [7:0] v273 = {v254, v256, v258, v260, v262, v264, v266, v268};
  wire [31:0] v274 = {words[7:0], words[15:8], words[23:16], words[31:24]};
  wire [7:0] v277 = x + 8'h1;
  wire [7:0] v280 = x + 8'h0;
  wire [7:0] v283 = x + 8'h3;
  wire [7:0] v286 = x + 8'h2;
  wire [7:0] v289 = x + 8'h5;
  wire [7:0] v292 = x + 8'h4;
  wire [7:0] v295 = v277 << 8'h0;
  wire [7:0] v296 = 8'h0 ^ v295;
  wire [7:0] v298 = v280 << 8'h0;
  wire [7:0] v299 = v296 ^ v298;
  wire [7:0] v301 = v283 << 8'h1;
  wire [7:0] v302 = v299 ^ v301;
  wire [7:0] v304 = v286 << 8'h1;
  wire [7:0] v305 = v302 ^ v304;
  wire [7:0] v307 = v289 << 8'h2;
  wire [7:0] v308 = v305 ^ v307;
  wire [7:0] v310 = v292 << 8'h2;
  wire [7:0] v311 = v308 ^ v310;
  wire [47:0] v312 = {v292, v289, v286, v283, v280, v277};
  wire [7:0] v315 = x >> 8'h8;
  wire [7:0] v316 = x ^ v315;
  wire [7:0] v318 = v316 >> 8'h4;
  wire [7:0] v319 = v316 ^ v318;
  wire [7:0] v321 = v319 >> 8'h2;
  wire [7:0] v322 = v319 ^ v321;
  wire v325 = y[7] ^ x[0];
  wire v328 = y[6] ^ x[0];
  wire [5:0] v330 = {y[4:0], v325};
  wire [6:0] v331 = {v330, v328};
  wire v334 = y[5] ^ x[0];
  wire [7:0] v335 = {v331, v334};
  wire v344 = 1'h0 | x[0];
  wire v348 = 1'h0 | x[1];
  wire v352 = 1'h0 | x[2];
  wire v356 = 1'h0 | x[3];
  wire v360 = 1'h0 | x[4];
  wire v364 = 1'h0 | x[5];
  wire v368 = 1'h0 | x[6];
  wire v372 = 1'h0 | x[7];
  wire [3:0] v374 = v372 ? 4'h7 : 4'h8;
  wire [3:0] v375 = v368 ? 4'h6 : v374;
  wire [3:0] v376 = v364 ? 4'h5 : v375;
  wire [3:0] v377 = v360 ? 4'h4 : v376;
  wire [3:0] v378 = v356 ? 4'h3 : v377;
  wire [3:0] v379 = v352 ? 4'h2 : v378;
  wire [3:0] v380 = v348 ? 4'h1 : v379;
  wire [3:0] v381 = v344 ? 4'h0 : v380;
  wire [7:0] v382 = {4'h0, x[3], x[2], x[1], 1'h0};
  wire [7:0] v392 = words[3] ? 8'h3 : 8'h4;
  wire [7:0] v393 = words[2] ? 8'h2 : v392;
  wire [7:0] v394 = words[1] ? 8'h1 : v393;
  wire [7:0] v395 = words[0] ? 8'h0 : v394;
  wire [3:0] v397 = v395[7:4];
  wire [3:0] v399 = v397 ^ 4'h0;
  wire [3:0] v400 = v395[3:0];
  wire [7:0] v402 = {v399, v400};
  wire [7:0] v404 = v402 + 8'h1;
  wire [7:0] v407 = v404 + 8'h1;
  wire [7:0] v410 = v407 + 8'h1;
  wire [7:0] v413 = v410 + 8'h1;
  wire [7:0] v414 = words[11] ? v410 : v413;
  wire [7:0] v415 = words[10] ? v407 : v414;
  wire [7:0] v416 = words[9] ? v404 : v415;
  wire [3:0] v417 = v416[3:0];
  wire [3:0] v418 = words[8] ? v400 : v417;
  wire [3:0] v419 = v416[7:4];
  wire [3:0] v420 = words[8] ? v399 : v419;
  wire [3:0] v423 = v420 ^ 4'h1;
  wire [7:0] v425 = {v423, v418};
  wire [7:0] v427 = v425 + 8'h1;
  wire [7:0] v430 = v427 + 8'h1;
  wire [7:0] v433 = v430 + 8'h1;
  wire [7:0] v436 = v433 + 8'h1;
  wire [7:0] v437 = words[19] ? v433 : v436;
  wire [7:0] v438 = words[18] ? v430 : v437;
  wire [7:0] v439 = words[17] ? v427 : v438;
  wire [3:0] v440 = v439[3:0];
  wire [3:0] v441 = words[16] ? v418 : v440;
  wire [3:0] v442 = v439[7:4];
  wire [3:0] v443 = words[16] ? v423 : v442;
  wire [3:0] v446 = v443 ^ 4'h2;
  wire [7:0] v448 = {v446, v441};
  wire [7:0] v450 = v448 + 8'h1;
  wire [7:0] v453 = v450 + 8'h1;
  wire [7:0] v456 = v453 + 8'h1;
  wire [7:0] v459 = v456 + 8'h1;
  wire [7:0] v460 = words[27] ? v456 : v459;
  wire [7:0] v461 = words[26] ? v453 : v460;
  wire [7:0] v462 = words[25] ? v450 : v461;
  wire [3:0] v463 = v462[3:0];
  wire [3:0] v464 = words[24] ? v441 : v463;
  wire [3:0] v465 = v462[7:4];
  wire [3:0] v466 = words[24] ? v446 : v465;
  wire [3:0] v469 = v466 ^ 4'h3;
  wire [3:0] v470 = words[31] ? v466 : v469;
  wire [3:0] v471 = words[23] ? v441 : v464;
  wire [3:0] v472 = words[23] ? v443 : v470;
  wire [3:0] v473 = words[15] ? v418 : v471;
  wire [3:0] v474 = words[15] ? v420 : v472;
  wire [3:0] v475 = v395[3:0];
  wire [3:0] v476 = words[7] ? v475 : v473;
  wire [3:0] v477 = v395[7:4];
  wire [3:0] v478 = words[7] ? v477 : v474;
  wire [7:0] v479 = {v478, v476};
  wire v482 = x[0] ^ y[0];
  wire v485 = x[1] ^ y[0];
  wire v488 = x[2] ^ y[0];
  wire v491 = x[3] ^ y[0];
  wire v494 = x[4] ^ y[0];
  wire v497 = x[5] ^ y[0];
  wire v500 = x[6] ^ y[0];
  wire v503 = x[7] ^ y[0];
  wire [7:0] v504 = {v503, v500, v497, v494, v491, v488, v485, v482};
  wire v516 = a & words[0];
  wire v517 = a & words[8];
  wire v518 = a & words[16];
  wire v525 = ~y[0];
  wire v526 = x[0] & v525;
  wire v530 = ~y[1];
  wire v531 = x[1] & v530;
  wire v535 = ~y[2];
  wire v536 = x[2] & v535;
  wire v540 = ~y[3];
  wire v541 = x[3] & v540;
  wire v545 = ~y[4];
  wire v546 = x[4] & v545;
  wire v550 = ~y[5];
  wire v551 = x[5] & v550;
  wire v555 = ~y[6];
  wire v556 = x[6] & v555;
  wire v560 = ~y[7];
  wire v561 = x[7] & v560;
  assign reversed = v8;
  assign found = v40;
  assign first = v55;
  assign last = v72;
  assign odd = v163;
  assign skipped = v164;
  assign summed = v273;
  assign count = v196;
  assign swapped = v274;
  assign nested = v311;
  assign grid = v312;
  assign halved = v322;
  assign repeated = v335;
  assign done = v382;
  assign zeros = v381;
  assign inner = v479;
  assign bounded = v504;
  reg [7:0] r17;
  always @(posedge clk or negedge rst_n)
    if (!rst_n) r17 <= 8'h0;
    else if (v516) r17 <= words[7:0];
  assign table_o[7:0] = r17;
  reg [7:0] r18;
  always @(posedge clk or negedge rst_n)
    if (!rst_n) r18 <= 8'h1;
    else if (v517) r18 <= words[15:8];
  assign table_o[15:8] = r18;
  reg [7:0] r19;
  always @(posedge clk or negedge rst_n)
    if (!rst_n) r19 <= 8'h2;
    else if (v518) r19 <= words[23:16];
  assign table_o[23:16] = r19;
  reg [31:0] r20;
  always @(posedge clk or negedge rst_n)
    if (!rst_n) r20 <= 32'h3;
    else if (a) r20 <= 32'h3;
  assign i = r20;
  reg r21;
  always @(posedge clk)
    if (v526) r21 <= a;
  assign held[0] = r21;
  reg r22;
  always @(posedge clk)
    if (v531) r22 <= a;
  assign held[1] = r22;
  reg r23;
  always @(posedge clk)
    if (v536) r23 <= a;
  assign held[2] = r23;
  reg r24;
  always @(posedge clk)
    if (v541) r24 <= a;
  assign held[3] = r24;
  reg r25;
  always @(posedge clk)
    if (v546) r25 <= a;
  assign held[4] = r25;
  reg r26;
  always @(posedge clk)
    if (v551) r26 <= a;
  assign held[5] = r26;
  reg r27;
  always @(posedge clk)
    if (v556) r27 <= a;
  assign held[6] = r27;
  reg r28;
  always @(posedge clk)
    if (v561) r28 <= a;
  assign held[7] = r28;
endmodule
