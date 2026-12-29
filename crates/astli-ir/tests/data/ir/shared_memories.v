module top (
  input wire clk,
  input wire we,
  input wire other,
  input wire [1:0] be,
  input wire [1:0] a,
  input wire [1:0] b,
  input wire [1:0] c,
  input wire [7:0] x,
  input wire [7:0] y,
  output wire [7:0] two_o,
  output wire [7:0] bytes_o,
  output wire [7:0] fixed_o,
  output wire [7:0] both_o,
  output wire [7:0] swap_o,
  output wire [7:0] ports_o,
  output wire [7:0] counted
);
  wire [31:0] two;
  wire [31:0] fixed;
  wire [31:0] both;
  wire [31:0] two_more;
  wire [31:0] swap;
  wire [31:0] ports;
  wire [31:0] bytes;
  wire [5:0] v2_at = c * 6'd8;
  wire [7:0] v2 = v2_at < 6'd32 ? two[v2_at[4:0] +: 8] : 8'bx;
  wire [5:0] v5_at = b * 6'd8;
  wire [7:0] v5 = v5_at < 6'd32 ? bytes[v5_at[4:0] +: 8] : 8'bx;
  wire [5:0] v8_at = c * 6'd8;
  wire [7:0] v8 = v8_at < 6'd32 ? fixed[v8_at[4:0] +: 8] : 8'bx;
  wire [7:0] v12 = counted ^ x;
  wire [5:0] v15_at = c * 6'd8;
  wire [7:0] v15 = v15_at < 6'd32 ? both[v15_at[4:0] +: 8] : 8'bx;
  wire [5:0] v18_at = c * 6'd8;
  wire [7:0] v18 = v18_at < 6'd32 ? two_more[v18_at[4:0] +: 8] : 8'bx;
  wire [7:0] v19 = v15 ^ v18;
  wire [5:0] v22_at = c * 6'd8;
  wire [7:0] v22 = v22_at < 6'd32 ? swap[v22_at[4:0] +: 8] : 8'bx;
  wire [5:0] v25_at = c * 6'd8;
  wire [7:0] v25 = v25_at < 6'd32 ? ports[v25_at[4:0] +: 8] : 8'bx;
  wire [5:0] v30_at = a * 6'd8;
  wire [31:0] v30 = (two & ~({24'h0, {8{1'b1}}} << v30_at)) | ({24'h0, x} << v30_at);
  wire [31:0] v32 = we ? v30 : two;
  wire [5:0] v37_at = b * 6'd8;
  wire [31:0] v37 = (v32 & ~({24'h0, {8{1'b1}}} << v37_at)) | ({24'h0, y} << v37_at);
  wire [31:0] v38 = other ? v37 : v32;
  wire [7:0] v42 = we ? x : fixed[7:0];
  wire [7:0] v45 = other ? y : v42;
  wire [7:0] v48 = ~x;
  wire [1:0] v51 = {1'h0, a[0]};
  wire [31:0] v53 = {fixed[31:8], v45};
  wire [5:0] v54_at = v51 * 6'd8;
  wire [31:0] v54 = (v53 & ~({24'h0, {8{1'b1}}} << v54_at)) | ({24'h0, v48} << v54_at);
  wire [31:0] v56 = {fixed[31:8], v45};
  wire [31:0] v57 = be[0] ? v54 : v56;
  wire [23:0] v60 = v57[23:0];
  wire [31:0] v61 = {y, v60};
  wire [5:0] v66_at = a * 6'd8;
  wire [31:0] v66 = (both & ~({24'h0, {8{1'b1}}} << v66_at)) | ({24'h0, counted} << v66_at);
  wire [31:0] v68 = we ? v66 : both;
  wire [5:0] v73_at = b * 6'd8;
  wire [31:0] v73 = (v68 & ~({24'h0, {8{1'b1}}} << v73_at)) | ({24'h0, y} << v73_at);
  wire [31:0] v74 = other ? v73 : v68;
  wire [5:0] v79_at = a * 6'd8;
  wire [31:0] v79 = (two_more & ~({24'h0, {8{1'b1}}} << v79_at)) | ({24'h0, counted} << v79_at);
  wire [31:0] v81 = we ? two_more : v79;
  wire [5:0] v86_at = b * 6'd8;
  wire [31:0] v86 = (v81 & ~({24'h0, {8{1'b1}}} << v86_at)) | ({24'h0, x} << v86_at);
  wire [31:0] v87 = other ? v86 : v81;
  wire [5:0] v91_at = b * 6'd8;
  wire [7:0] v91 = v91_at < 6'd32 ? swap[v91_at[4:0] +: 8] : 8'bx;
  wire [7:0] v93 = v91 ^ x;
  wire [5:0] v96_at = a * 6'd8;
  wire [31:0] v96 = (swap & ~({24'h0, {8{1'b1}}} << v96_at)) | ({24'h0, v93} << v96_at);
  wire [31:0] v98 = we ? v96 : swap;
  wire [5:0] v103_at = a * 6'd8;
  wire [7:0] v103 = v103_at < 6'd32 ? swap[v103_at[4:0] +: 8] : 8'bx;
  wire [5:0] v105_at = b * 6'd8;
  wire [31:0] v105 = (v98 & ~({24'h0, {8{1'b1}}} << v105_at)) | ({24'h0, v103} << v105_at);
  wire [31:0] v106 = other ? v105 : v98;
  wire [1:0] v111 = a + 2'h0;
  wire [5:0] v113_at = v111 * 6'd8;
  wire [31:0] v113 = (ports & ~({24'h0, {8{1'b1}}} << v113_at)) | ({24'h0, x} << v113_at);
  wire [31:0] v115 = be[0] ? v113 : ports;
  wire [1:0] v120 = b ^ 2'h0;
  wire [5:0] v121_at = v120 * 6'd8;
  wire [31:0] v121 = (v115 & ~({24'h0, {8{1'b1}}} << v121_at)) | ({24'h0, y} << v121_at);
  wire [31:0] v122 = we ? v121 : v115;
  wire [1:0] v127 = a + 2'h1;
  wire [5:0] v128_at = v127 * 6'd8;
  wire [31:0] v128 = (v122 & ~({24'h0, {8{1'b1}}} << v128_at)) | ({24'h0, x} << v128_at);
  wire [31:0] v129 = be[1] ? v128 : v122;
  wire [1:0] v134 = b ^ 2'h1;
  wire [5:0] v135_at = v134 * 6'd8;
  wire [31:0] v135 = (v129 & ~({24'h0, {8{1'b1}}} << v135_at)) | ({24'h0, y} << v135_at);
  wire [31:0] v136 = we ? v135 : v129;
  wire [7:0] v141 = x ^ y;
  wire [5:0] v143_at = c * 6'd8;
  wire [31:0] v143 = (v136 & ~({24'h0, {8{1'b1}}} << v143_at)) | ({24'h0, v141} << v143_at);
  wire [31:0] v144 = other ? v143 : v136;
  wire [5:0] v149_at = a * 6'd8;
  wire [31:0] v149 = (bytes & ~({28'h0, {4{1'b1}}} << v149_at)) | ({28'h0, x[3:0]} << v149_at);
  wire [31:0] v151 = be[0] ? v149 : bytes;
  wire [5:0] v155_at = b * 6'd8 + 6'd4;
  wire [31:0] v155 = (v151 & ~({28'h0, {4{1'b1}}} << v155_at)) | ({28'h0, y[3:0]} << v155_at);
  wire [31:0] v156 = be[1] ? v155 : v151;
  wire [5:0] v161_at = c * 6'd8;
  wire [31:0] v161 = (v156 & ~({24'h0, {8{1'b1}}} << v161_at)) | ({24'h0, x} << v161_at);
  wire [31:0] v162 = we ? v161 : v156;
  reg [31:0] r1;
  always @(posedge clk)
    r1 <= v38;
  assign two = r1;
  assign two_o = v2;
  reg [31:0] r5;
  always @(posedge clk)
    r5 <= v162;
  assign bytes = r5;
  assign bytes_o = v5;
  reg [31:0] r10;
  always @(posedge clk)
    r10 <= v61;
  assign fixed = r10;
  assign fixed_o = v8;
  reg [7:0] r12;
  always @(posedge clk)
    r12 <= v12;
  assign counted = r12;
  reg [31:0] r13;
  always @(posedge clk)
    r13 <= v74;
  assign both = r13;
  reg [31:0] r14;
  always @(posedge clk)
    r14 <= v87;
  assign two_more = r14;
  assign both_o = v19;
  reg [31:0] r17;
  always @(posedge clk)
    r17 <= v106;
  assign swap = r17;
  assign swap_o = v22;
  reg [31:0] r19;
  always @(posedge clk)
    r19 <= v144;
  assign ports = r19;
  assign ports_o = v25;
endmodule
