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
  output wire [2:0] counted_as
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
  wire [7:0] v54 = {5'h0, n};
  wire [7:0] v55 = s >> v54;
  wire [7:0] v57 = v55 | a;
  wire v60 = a < b;
  wire v63 = b <= a;
  wire [7:0] v67 = {{4{t[3]}}, t};
  wire v68 = $signed(s) <= $signed(v67);
  wire [7:0] v72 = {{4{t[3]}}, t};
  wire v73 = $signed(v72) < $signed(s);
  wire v76 = a == s;
  wire [7:0] v80 = {{4{t[3]}}, t};
  wire v81 = a != v80;
  wire [5:0] v82 = {v60, v63, v68, v73, v76, v81};
  wire v85 = a == 8'hff;
  wire v88 = a == 8'hff;
  wire v89 = ~v88;
  wire v92 = a != 8'h0;
  wire v95 = a != 8'h0;
  wire v96 = ~v95;
  wire v98 = ^a;
  wire v100 = ^a;
  wire v101 = ~v100;
  wire v104 = a != 8'h0;
  wire v105 = ~v104;
  wire [6:0] v106 = {v85, v89, v92, v96, v98, v101, v105};
  wire v109 = a != 8'h0;
  wire v112 = b != 8'h0;
  wire v113 = v109 & v112;
  wire v116 = a != 8'h0;
  wire v118 = v116 | c;
  wire v122 = a != 8'h0;
  wire v123 = ~c;
  wire v124 = v123 | v122;
  wire v127 = a != 8'h0;
  wire v130 = b != 8'h0;
  wire v131 = v127 == v130;
  wire [3:0] v132 = {v113, v118, v124, v131};
  wire [7:0] v137 = {{4{t[3]}}, t};
  wire [7:0] v138 = c ? s : v137;
  wire [7:0] v141 = 8'h0 - b;
  wire [7:0] v145 = a & 8'h93;
  wire v146 = v145 == 8'h81;
  wire [7:0] v150 = a & 8'hf0;
  wire v151 = v150 == 8'h0;
  wire v152 = ~v151;
  wire v157 = a == b;
  wire [4:0] v158 = {v146, v152, 1'h0, 1'h1, v157};
  wire v161 = a == 8'h3;
  wire v163 = 8'h10 <= a;
  wire v165 = a <= 8'h1f;
  wire v166 = v163 & v165;
  wire v167 = v161 | v166;
  wire [7:0] v170 = a & 8'hf0;
  wire v171 = v170 == 8'hc0;
  wire v172 = v167 | v171;
  wire v175 = 3'h1 <= n;
  wire v177 = n <= 3'h4;
  wire v178 = v175 & v177;
  wire v180 = n == 3'h6;
  wire v181 = v178 | v180;
  wire v184 = s == 8'hff;
  wire v186 = $signed(8'hf7) <= $signed(s);
  wire v188 = $signed(s) <= $signed(8'hfb);
  wire v189 = v186 & v188;
  wire v190 = v184 | v189;
  wire [2:0] v191 = {v172, v181, v190};
  wire [31:0] v194 = {31'h0, a[0]};
  wire [31:0] v197 = {31'h0, a[1]};
  wire [31:0] v198 = v194 + v197;
  wire [31:0] v201 = {31'h0, a[2]};
  wire [31:0] v202 = v198 + v201;
  wire [31:0] v205 = {31'h0, a[3]};
  wire [31:0] v206 = v202 + v205;
  wire [31:0] v209 = {31'h0, a[4]};
  wire [31:0] v210 = v206 + v209;
  wire [31:0] v213 = {31'h0, a[5]};
  wire [31:0] v214 = v210 + v213;
  wire [31:0] v217 = {31'h0, a[6]};
  wire [31:0] v218 = v214 + v217;
  wire [31:0] v221 = {31'h0, a[7]};
  wire [31:0] v222 = v218 + v221;
  wire [3:0] v223 = v222[3:0];
  wire [3:0] v226 = {3'h0, a[0]};
  wire [3:0] v229 = {3'h0, a[1]};
  wire [3:0] v230 = v226 + v229;
  wire [3:0] v233 = {3'h0, a[2]};
  wire [3:0] v234 = v230 + v233;
  wire [3:0] v237 = {3'h0, a[3]};
  wire [3:0] v238 = v234 + v237;
  wire [3:0] v241 = {3'h0, a[4]};
  wire [3:0] v242 = v238 + v241;
  wire [3:0] v245 = {3'h0, a[5]};
  wire [3:0] v246 = v242 + v245;
  wire [3:0] v249 = {3'h0, a[6]};
  wire [3:0] v250 = v246 + v249;
  wire [3:0] v253 = {3'h0, a[7]};
  wire [3:0] v254 = v250 + v253;
  wire v256 = v254 == 4'h1;
  wire [3:0] v259 = {3'h0, a[0]};
  wire [3:0] v262 = {3'h0, a[1]};
  wire [3:0] v263 = v259 + v262;
  wire [3:0] v266 = {3'h0, a[2]};
  wire [3:0] v267 = v263 + v266;
  wire [3:0] v270 = {3'h0, a[3]};
  wire [3:0] v271 = v267 + v270;
  wire [3:0] v274 = {3'h0, a[4]};
  wire [3:0] v275 = v271 + v274;
  wire [3:0] v278 = {3'h0, a[5]};
  wire [3:0] v279 = v275 + v278;
  wire [3:0] v282 = {3'h0, a[6]};
  wire [3:0] v283 = v279 + v282;
  wire [3:0] v286 = {3'h0, a[7]};
  wire [3:0] v287 = v283 + v286;
  wire v289 = v287 <= 4'h1;
  wire [2:0] v291 = {v256, v289, 1'h0};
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
  assign unsigned_context = v57;
  assign compared = v82;
  assign reduced = v106;
  assign logical = v132;
  assign chosen = v138;
  assign constant_arm = v141;
  assign matched = v158;
  assign inside_set = v191;
  assign counted = v223;
  assign counted_as = v291;
endmodule
