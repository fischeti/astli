module top (
  input wire [7:0] a,
  input wire [7:0] b,
  input wire [7:0] s,
  input wire [3:0] t,
  input wire [2:0] n,
  input wire c,
  output wire [8:0] sum,
  output wire [15:0] product,
  output wire [7:0] quotient,
  output wire [7:0] remainder,
  output wire [7:0] signed_quotient,
  output wire [7:0] signed_remainder,
  output wire [7:0] left,
  output wire [7:0] right,
  output wire [7:0] wide_amount,
  output wire [7:0] arithmetic,
  output wire [7:0] unsigned_context,
  output wire [5:0] compared,
  output wire [6:0] reduced,
  output wire [3:0] logical,
  output wire [7:0] chosen,
  output wire [7:0] constant_arm,
  output wire [4:0] matched,
  output wire [2:0] inside_set,
  output wire [3:0] counted,
  output wire [2:0] counted_as,
  output wire [7:0] squared,
  output wire [7:0] raised,
  output wire [7:0] of_three,
  output wire [7:0] never_raised,
  output wire [7:0] signed_raised,
  output wire [7:0] inverse
);
  wire [8:0] v2 = {1'h0, a};
  wire [8:0] v5 = {1'h0, b};
  wire [8:0] v6 = v2 + v5;
  wire [15:0] v9 = {{8{s[7]}}, s};
  wire [15:0] v12 = {{12{t[3]}}, t};
  wire [15:0] v13 = v9 * v12;
  wire [7:0] v16 = a / b;
  wire [7:0] v19 = a % b;
  wire [7:0] v23 = {{4{t[3]}}, t};
  wire [7:0] v24 = $signed(s) / $signed(v23);
  wire [7:0] v28 = {{4{t[3]}}, t};
  wire [7:0] v29 = $signed(s) % $signed(v28);
  wire [7:0] v33 = {5'h0, n};
  wire [7:0] v34 = a << v33;
  wire [7:0] v38 = {5'h0, n};
  wire [7:0] v39 = a >> v38;
  wire [10:0] v42 = {a, n};
  wire [10:0] v44 = 11'h1 << v42;
  wire [7:0] v45 = v44[7:0];
  wire [7:0] v49 = {5'h0, n};
  wire [7:0] v50 = $signed(s) >>> v49;
  wire [7:0] v52 = a * a;
  wire [7:0] v56 = n[0] ? a : 8'h1;
  wire [7:0] v57 = a * a;
  wire [7:0] v59 = n[1] ? v57 : 8'h1;
  wire [7:0] v60 = v56 * v59;
  wire [7:0] v61 = v57 * v57;
  wire [7:0] v63 = n[2] ? v61 : 8'h1;
  wire [7:0] v64 = v60 * v63;
  wire [31:0] v68 = n[0] ? 32'h3 : 32'h1;
  wire [31:0] v71 = n[1] ? 32'h9 : 32'h1;
  wire [31:0] v72 = v68 * v71;
  wire [31:0] v75 = n[2] ? 32'h51 : 32'h1;
  wire [31:0] v76 = v72 * v75;
  wire [7:0] v77 = v76[7:0];
  wire [7:0] v82 = t[0] ? s : 8'h1;
  wire [7:0] v83 = s * s;
  wire [7:0] v85 = t[1] ? v83 : 8'h1;
  wire [7:0] v86 = v82 * v85;
  wire [7:0] v87 = v83 * v83;
  wire [7:0] v89 = t[2] ? v87 : 8'h1;
  wire [7:0] v90 = v86 * v89;
  wire [7:0] v91 = v87 * v87;
  wire [7:0] v93 = t[3] ? v91 : 8'h1;
  wire [7:0] v94 = v90 * v93;
  wire v95 = s == 8'h1;
  wire v97 = s == 8'hff;
  wire v98 = v95 | v97;
  wire [7:0] v100 = t[0] ? s : 8'h1;
  wire [7:0] v102 = v98 ? v100 : 8'h0;
  wire [7:0] v104 = t[3] ? v102 : v94;
  wire v107 = s == 8'h1;
  wire v109 = s == 8'hff;
  wire v110 = v107 | v109;
  wire [7:0] v112 = v110 ? s : 8'h0;
  wire [7:0] v116 = {5'h0, n};
  wire [7:0] v117 = s >> v116;
  wire [7:0] v119 = v117 | a;
  wire v122 = a < b;
  wire v125 = b <= a;
  wire [7:0] v129 = {{4{t[3]}}, t};
  wire v130 = $signed(s) <= $signed(v129);
  wire [7:0] v134 = {{4{t[3]}}, t};
  wire v135 = $signed(v134) < $signed(s);
  wire v138 = a == s;
  wire [7:0] v142 = {{4{t[3]}}, t};
  wire v143 = a != v142;
  wire [5:0] v144 = {v122, v125, v130, v135, v138, v143};
  wire v147 = a == 8'hff;
  wire v150 = a == 8'hff;
  wire v151 = ~v150;
  wire v154 = a != 8'h0;
  wire v157 = a != 8'h0;
  wire v158 = ~v157;
  wire v160 = ^a;
  wire v162 = ^a;
  wire v163 = ~v162;
  wire v166 = a != 8'h0;
  wire v167 = ~v166;
  wire [6:0] v168 = {v147, v151, v154, v158, v160, v163, v167};
  wire v171 = a != 8'h0;
  wire v174 = b != 8'h0;
  wire v175 = v171 & v174;
  wire v178 = a != 8'h0;
  wire v180 = v178 | c;
  wire v184 = a != 8'h0;
  wire v185 = ~c;
  wire v186 = v185 | v184;
  wire v189 = a != 8'h0;
  wire v192 = b != 8'h0;
  wire v193 = v189 == v192;
  wire [3:0] v194 = {v175, v180, v186, v193};
  wire [7:0] v199 = {{4{t[3]}}, t};
  wire [7:0] v200 = c ? s : v199;
  wire [7:0] v203 = 8'h0 - b;
  wire [7:0] v207 = a & 8'h93;
  wire v208 = v207 == 8'h81;
  wire [7:0] v212 = a & 8'hf0;
  wire v213 = v212 == 8'h0;
  wire v214 = ~v213;
  wire v219 = a == b;
  wire [4:0] v220 = {v208, v214, 1'h0, 1'h1, v219};
  wire v223 = a == 8'h3;
  wire v225 = 8'h10 <= a;
  wire v227 = a <= 8'h1f;
  wire v228 = v225 & v227;
  wire v229 = v223 | v228;
  wire [7:0] v232 = a & 8'hf0;
  wire v233 = v232 == 8'hc0;
  wire v234 = v229 | v233;
  wire v237 = 3'h1 <= n;
  wire v239 = n <= 3'h4;
  wire v240 = v237 & v239;
  wire v242 = n == 3'h6;
  wire v243 = v240 | v242;
  wire v246 = s == 8'hff;
  wire v248 = $signed(8'hf7) <= $signed(s);
  wire v250 = $signed(s) <= $signed(8'hfb);
  wire v251 = v248 & v250;
  wire v252 = v246 | v251;
  wire [2:0] v253 = {v234, v243, v252};
  wire [31:0] v256 = {31'h0, a[0]};
  wire [31:0] v259 = {31'h0, a[1]};
  wire [31:0] v260 = v256 + v259;
  wire [31:0] v263 = {31'h0, a[2]};
  wire [31:0] v264 = v260 + v263;
  wire [31:0] v267 = {31'h0, a[3]};
  wire [31:0] v268 = v264 + v267;
  wire [31:0] v271 = {31'h0, a[4]};
  wire [31:0] v272 = v268 + v271;
  wire [31:0] v275 = {31'h0, a[5]};
  wire [31:0] v276 = v272 + v275;
  wire [31:0] v279 = {31'h0, a[6]};
  wire [31:0] v280 = v276 + v279;
  wire [31:0] v283 = {31'h0, a[7]};
  wire [31:0] v284 = v280 + v283;
  wire [3:0] v285 = v284[3:0];
  wire [3:0] v288 = {3'h0, a[0]};
  wire [3:0] v291 = {3'h0, a[1]};
  wire [3:0] v292 = v288 + v291;
  wire [3:0] v295 = {3'h0, a[2]};
  wire [3:0] v296 = v292 + v295;
  wire [3:0] v299 = {3'h0, a[3]};
  wire [3:0] v300 = v296 + v299;
  wire [3:0] v303 = {3'h0, a[4]};
  wire [3:0] v304 = v300 + v303;
  wire [3:0] v307 = {3'h0, a[5]};
  wire [3:0] v308 = v304 + v307;
  wire [3:0] v311 = {3'h0, a[6]};
  wire [3:0] v312 = v308 + v311;
  wire [3:0] v315 = {3'h0, a[7]};
  wire [3:0] v316 = v312 + v315;
  wire v318 = v316 == 4'h1;
  wire [3:0] v321 = {3'h0, a[0]};
  wire [3:0] v324 = {3'h0, a[1]};
  wire [3:0] v325 = v321 + v324;
  wire [3:0] v328 = {3'h0, a[2]};
  wire [3:0] v329 = v325 + v328;
  wire [3:0] v332 = {3'h0, a[3]};
  wire [3:0] v333 = v329 + v332;
  wire [3:0] v336 = {3'h0, a[4]};
  wire [3:0] v337 = v333 + v336;
  wire [3:0] v340 = {3'h0, a[5]};
  wire [3:0] v341 = v337 + v340;
  wire [3:0] v344 = {3'h0, a[6]};
  wire [3:0] v345 = v341 + v344;
  wire [3:0] v348 = {3'h0, a[7]};
  wire [3:0] v349 = v345 + v348;
  wire v351 = v349 <= 4'h1;
  wire [2:0] v353 = {v318, v351, 1'h0};
  assign sum = v6;
  assign product = v13;
  assign quotient = v16;
  assign remainder = v19;
  assign signed_quotient = v24;
  assign signed_remainder = v29;
  assign left = v34;
  assign right = v39;
  assign wide_amount = v45;
  assign arithmetic = v50;
  assign squared = v52;
  assign raised = v64;
  assign of_three = v77;
  assign never_raised = 8'h1;
  assign signed_raised = v104;
  assign inverse = v112;
  assign unsigned_context = v119;
  assign compared = v144;
  assign reduced = v168;
  assign logical = v194;
  assign chosen = v200;
  assign constant_arm = v203;
  assign matched = v220;
  assign inside_set = v253;
  assign counted = v285;
  assign counted_as = v353;
endmodule
