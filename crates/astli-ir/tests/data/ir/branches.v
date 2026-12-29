module top (
  input wire a,
  input wire b,
  input wire c,
  input wire [1:0] sel,
  input wire [7:0] x,
  input wire [7:0] y,
  input wire [3:0] s,
  output wire [7:0] partial,
  output wire [7:0] nested,
  output wire [7:0] defaulted,
  output wire [7:0] full,
  output wire [7:0] wild,
  output wire [7:0] masked,
  output wire [7:0] ranged,
  output wire [7:0] overlapping,
  output wire [7:0] member,
  output wire [7:0] one_of,
  output wire [7:0] first,
  output wire [7:0] chained,
  output wire [7:0] chosen,
  output wire [7:0] listed,
  output wire [7:0] starred,
  output wire [7:0] latched,
  output wire [7:0] half,
  output wire [7:0] read_back,
  output wire [7:0] missing,
  output wire [7:0] sometimes,
  output wire [7:0] silent,
  output wire [2:0] sign,
  output wire [7:0] decoded,
  output wire [7:0] untouched,
  output wire [7:0] alternative,
  output wire [7:0] guarded
);
  wire [1:0] state;
  wire [3:0] hot;
  wire [3:0] v5 = a ? y[7:4] : x[3:0];
  wire [7:0] v6 = {x[7:4], v5};
  wire [7:0] v11 = b ? x : y;
  wire [7:0] v16 = c ? 8'h0 : x;
  wire [7:0] v18 = b ? v16 : y;
  wire [7:0] v19 = a ? v11 : v18;
  wire v22 = sel == 2'h1;
  wire v24 = sel == 2'h2;
  wire v25 = v22 | v24;
  wire v27 = sel == 2'h3;
  wire [7:0] v31 = v25 ? x : v27 ? y : 8'h0;
  wire v34 = sel == 2'h0;
  wire v36 = sel == 2'h1;
  wire v38 = sel == 2'h2;
  wire [7:0] v44 = x + y;
  wire [7:0] v45 = v34 ? x : v36 ? y : v38 ? 8'hff : v44;
  wire [3:0] v49 = x[3:0] & 4'h8;
  wire v50 = v49 == 4'h8;
  wire [3:0] v53 = x[3:0] & 4'hc;
  wire v54 = v53 == 4'h4;
  wire [3:0] v57 = x[3:0] & 4'hd;
  wire v58 = v57 == 4'h1;
  wire [7:0] v63 = v50 ? 8'h3 : v54 ? 8'h2 : v58 ? 8'h1 : 8'h0;
  wire [3:0] v67 = x[3:0] & 4'h9;
  wire v68 = v67 == 4'h8;
  wire [3:0] v71 = x[3:0] & 4'ha;
  wire v72 = v71 == 4'h2;
  wire [7:0] v75 = ~y;
  wire [7:0] v77 = v68 ? y : v72 ? v75 : x;
  wire v80 = 8'h3 <= x;
  wire v82 = x <= 8'h28;
  wire v83 = v80 & v82;
  wire [7:0] v86 = x & 8'h8f;
  wire v87 = v86 == 8'h81;
  wire v89 = x == 8'hc8;
  wire v90 = v87 | v89;
  wire [7:0] v94 = v83 ? y : v90 ? 8'hff : 8'h0;
  wire v97 = s == 4'hf;
  wire v99 = s == 4'h7;
  wire [2:0] v103 = v97 ? 3'h1 : v99 ? 3'h2 : 3'h0;
  wire [3:0] v108 = x[3:0] & 4'h8;
  wire v109 = v108 == 4'h8;
  wire [3:0] v112 = x[3:0] & 4'h4;
  wire v113 = v112 == 4'h4;
  wire [3:0] v116 = x[3:0] & 4'h2;
  wire v117 = v116 == 4'h2;
  wire [7:0] v121 = a ? 8'h0 : y;
  wire [1:0] v124 = v121[1:0];
  wire [1:0] v126 = v109 ? 2'h1 : v113 ? y[1:0] : v117 ? v124 : y[1:0];
  wire [1:0] v129 = v121[3:2];
  wire [1:0] v131 = v109 ? 2'h0 : v113 ? x[5:4] : v117 ? v129 : y[3:2];
  wire [1:0] v134 = v121[5:4];
  wire [1:0] v136 = v109 ? y[5:4] : v113 ? x[7:6] : v117 ? v134 : y[5:4];
  wire v139 = v121[6];
  wire v141 = v109 ? y[6] : v113 ? y[6] : v117 ? v139 : y[6];
  wire v144 = v121[7];
  wire v145 = v109 ? y[7] : v113 ? y[7] : v117 ? v144 : b;
  wire [7:0] v146 = {v145, v141, v136, v131, v126};
  wire v149 = state == 2'h0;
  wire v151 = state == 2'h1;
  wire v153 = state == 2'h2;
  wire [7:0] v158 = v149 ? x : v151 ? y : v153 ? 8'h0 : 8'bx;
  wire v161 = x[3:0] == 4'h1;
  wire v163 = x[3:0] == 4'h2;
  wire [7:0] v167 = v161 ? x : v163 ? y : 8'bx;
  wire [7:0] v173 = a ? x : b ? y : 8'bx;
  wire v176 = sel == 2'h1;
  wire v182 = v176 ? x[0] : sel[1] ? 1'h0 : y[0];
  wire [6:0] v184 = v176 ? x[7:1] : y[7:1];
  wire [7:0] v185 = {v184, v182};
  wire [3:0] v189 = {2'h0, sel};
  wire [3:0] v190 = 4'h1 << v189;
  wire v193 = 1'h1 == hot[0];
  wire v195 = 1'h1 == hot[3];
  wire v196 = v193 | v195;
  wire v198 = 1'h1 == hot[1];
  wire [7:0] v202 = v196 ? x : v198 ? y : 8'h0;
  wire v205 = 1'h1 == hot[0];
  wire v207 = 1'h1 == hot[1];
  wire [3:0] v212 = v205 ? x[3:0] : v207 ? y[3:0] : 4'hf;
  wire [3:0] v214 = v205 ? x[7:4] : 4'hf;
  wire [7:0] v215 = {v214, v212};
  wire [7:0] v222 = ~x;
  wire [7:0] v224 = hot[0] ? x : hot[1] ? v222 : hot[2] ? 8'h0 : y;
  wire v229 = 1'h1 == hot[0];
  wire v231 = 1'h1 == hot[1];
  wire v233 = 1'h1 == hot[2];
  wire v235 = 1'h1 == hot[3];
  wire [7:0] v238 = ~y;
  wire [7:0] v242 = x + y;
  wire [7:0] v243 = v229 ? y : v231 ? v238 : v233 ? 8'h0 : v235 ? v242 : x;
  wire [7:0] v244 = a ? v243 : x;
  wire [7:0] v249 = a ? x : 8'hf;
  wire [7:0] v253 = b ? y : x;
  wire [7:0] v262 = a ? x : read_back;
  wire [7:0] v264 = v262 ^ y;
  wire v267 = sel == 2'h0;
  wire v269 = sel == 2'h2;
  wire [7:0] v272 = v267 ? x : y;
  wire v273 = v267 | v269;
  wire v276 = sel == 2'h0;
  wire v278 = sel == 2'h2;
  wire [7:0] v282 = v276 ? x : y;
  wire v283 = v276 ? a : v278;
  assign state = sel;
  assign partial = v6;
  assign nested = v19;
  assign defaulted = v31;
  assign full = v45;
  assign wild = v63;
  assign masked = v77;
  assign ranged = v94;
  assign sign = v103;
  assign overlapping = v146;
  assign member = v158;
  assign one_of = v167;
  assign first = v173;
  assign chained = v185;
  assign hot = v190;
  assign decoded = v202;
  assign untouched = v215;
  assign alternative = v224;
  assign guarded = v244;
  assign chosen = x;
  assign listed = v249;
  assign starred = v253;
  reg [7:0] r22;
  always @*
    if (a) r22 = x;
  assign latched = r22;
  reg [3:0] r23;
  always @*
    if (b) r23 = x[3:0];
  assign half[3:0] = r23;
  assign half[7:4] = y[3:0];
  reg [7:0] r25;
  always @*
    if (a) r25 = x;
  assign read_back = r25;
  assign sometimes = v264;
  reg [7:0] r27;
  always @*
    if (v273) r27 = v272;
  assign missing = r27;
  reg [7:0] r28;
  always @*
    if (v283) r28 = v282;
  assign silent = r28;
endmodule
