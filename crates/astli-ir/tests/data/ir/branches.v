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
  output wire [2:0] sign
);
  wire [1:0] state;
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
  wire [7:0] v31 = v27 ? y : 8'h0;
  wire [7:0] v32 = v25 ? x : v31;
  wire v35 = sel == 2'h0;
  wire v37 = sel == 2'h1;
  wire v39 = sel == 2'h2;
  wire [7:0] v45 = x + y;
  wire [7:0] v46 = v39 ? 8'hff : v45;
  wire [7:0] v47 = v37 ? y : v46;
  wire [7:0] v48 = v35 ? x : v47;
  wire [3:0] v52 = x[3:0] & 4'h8;
  wire v53 = v52 == 4'h8;
  wire [3:0] v56 = x[3:0] & 4'hc;
  wire v57 = v56 == 4'h4;
  wire [3:0] v60 = x[3:0] & 4'hd;
  wire v61 = v60 == 4'h1;
  wire [7:0] v66 = v61 ? 8'h1 : 8'h0;
  wire [7:0] v67 = v57 ? 8'h2 : v66;
  wire [7:0] v68 = v53 ? 8'h3 : v67;
  wire [3:0] v72 = x[3:0] & 4'h9;
  wire v73 = v72 == 4'h8;
  wire [3:0] v76 = x[3:0] & 4'ha;
  wire v77 = v76 == 4'h2;
  wire [7:0] v80 = ~y;
  wire [7:0] v82 = v77 ? v80 : x;
  wire [7:0] v83 = v73 ? y : v82;
  wire v86 = 8'h3 <= x;
  wire v88 = x <= 8'h28;
  wire v89 = v86 & v88;
  wire [7:0] v92 = x & 8'h8f;
  wire v93 = v92 == 8'h81;
  wire v95 = x == 8'hc8;
  wire v96 = v93 | v95;
  wire [7:0] v100 = v96 ? 8'hff : 8'h0;
  wire [7:0] v101 = v89 ? y : v100;
  wire v104 = s == 4'hf;
  wire v106 = s == 4'h7;
  wire [2:0] v110 = v106 ? 3'h2 : 3'h0;
  wire [2:0] v111 = v104 ? 3'h1 : v110;
  wire v114 = state == 2'h0;
  wire v116 = state == 2'h1;
  wire v118 = state == 2'h2;
  wire [7:0] v123 = v118 ? 8'h0 : 8'bx;
  wire [7:0] v124 = v116 ? y : v123;
  wire [7:0] v125 = v114 ? x : v124;
  wire v128 = x[3:0] == 4'h1;
  wire v130 = x[3:0] == 4'h2;
  wire [7:0] v134 = v130 ? y : 8'bx;
  wire [7:0] v135 = v128 ? x : v134;
  wire [7:0] v141 = b ? y : 8'bx;
  wire [7:0] v142 = a ? x : v141;
  wire v145 = sel == 2'h1;
  wire v150 = sel[1] ? 1'h0 : y[0];
  wire v152 = v145 ? x[0] : v150;
  wire [6:0] v154 = v145 ? x[7:1] : y[7:1];
  wire [7:0] v155 = {v154, v152};
  wire [7:0] v160 = a ? x : 8'hf;
  wire [7:0] v164 = b ? y : x;
  wire [7:0] v173 = a ? x : read_back;
  wire [7:0] v175 = v173 ^ y;
  wire v178 = sel == 2'h0;
  wire v180 = sel == 2'h2;
  wire [7:0] v183 = v178 ? x : y;
  wire v184 = v178 | v180;
  wire v187 = sel == 2'h0;
  wire v189 = sel == 2'h2;
  wire [7:0] v193 = v187 ? x : y;
  wire v194 = v187 ? a : v189;
  assign state = sel;
  assign partial = v6;
  assign nested = v19;
  assign defaulted = v32;
  assign full = v48;
  assign wild = v68;
  assign masked = v83;
  assign ranged = v101;
  assign sign = v111;
  assign member = v125;
  assign one_of = v135;
  assign first = v142;
  assign chained = v155;
  assign chosen = x;
  assign listed = v160;
  assign starred = v164;
  reg [7:0] r16;
  always @*
    if (a) r16 = x;
  assign latched = r16;
  reg [3:0] r17;
  always @*
    if (b) r17 = x[3:0];
  assign half[3:0] = r17;
  assign half[7:4] = y[3:0];
  reg [7:0] r19;
  always @*
    if (a) r19 = x;
  assign read_back = r19;
  assign sometimes = v175;
  reg [7:0] r21;
  always @*
    if (v184) r21 = v183;
  assign missing = r21;
  reg [7:0] r22;
  always @*
    if (v194) r22 = v193;
  assign silent = r22;
endmodule
