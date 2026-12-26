module top (
  input wire clk,
  input wire rst_n,
  input wire we,
  input wire other,
  input wire [1:0] be,
  input wire [3:0] a,
  input wire [3:0] b,
  input wire [15:0] x,
  input wire [15:0] y,
  output wire [15:0] plain_o,
  output wire [15:0] twice_o,
  output wire [15:0] bytes_o,
  output wire [15:0] past_o,
  output wire [15:0] reset_o,
  output wire [7:0] member_o
);
  wire [255:0] plain;
  wire [255:0] twice;
  wire [255:0] bytes;
  wire [175:0] past;
  wire [63:0] reset;
  wire [63:0] lines;
  wire [8:0] v5_at = a * 9'd16;
  wire [255:0] v5 = (plain & ~({240'h0, {16{1'b1}}} << v5_at)) | ({240'h0, x} << v5_at);
  wire [255:0] v7 = we ? v5 : plain;
  wire [8:0] v10_at = b * 9'd16;
  wire [15:0] v10 = v10_at < 9'd256 ? plain[v10_at[7:0] +: 16] : 16'bx;
  wire [15:0] v19 = we ? x : twice[63:48];
  wire [255:0] v21 = {twice[255:64], v19, twice[47:0]};
  wire [8:0] v22_at = a * 9'd16;
  wire [255:0] v22 = (v21 & ~({240'h0, {16{1'b1}}} << v22_at)) | ({240'h0, x} << v22_at);
  wire [15:0] v28 = we ? x : twice[63:48];
  wire [255:0] v30 = {twice[255:64], v28, twice[47:0]};
  wire [8:0] v31_at = b * 9'd16;
  wire [255:0] v31 = (v30 & ~({240'h0, {16{1'b1}}} << v31_at)) | ({240'h0, y} << v31_at);
  wire [15:0] v34 = we ? x : twice[63:48];
  wire [255:0] v36 = {twice[255:64], v34, twice[47:0]};
  wire [255:0] v37 = we ? v31 : v36;
  wire [255:0] v38 = other ? v22 : v37;
  wire [8:0] v41_at = b * 9'd16;
  wire [15:0] v41 = v41_at < 9'd256 ? twice[v41_at[7:0] +: 16] : 16'bx;
  wire [8:0] v47_at = a * 9'd16;
  wire [255:0] v47 = (bytes & ~({248'h0, {8{1'b1}}} << v47_at)) | ({248'h0, x[7:0]} << v47_at);
  wire [255:0] v49 = be[0] ? v47 : bytes;
  wire [8:0] v53_at = a * 9'd16 + 9'd8;
  wire [255:0] v53 = (v49 & ~({248'h0, {8{1'b1}}} << v53_at)) | ({248'h0, x[15:8]} << v53_at);
  wire [255:0] v54 = be[1] ? v53 : v49;
  wire [8:0] v57_at = b * 9'd16;
  wire [15:0] v57 = v57_at < 9'd256 ? bytes[v57_at[7:0] +: 16] : 16'bx;
  wire [3:0] v64 = 4'hb - a;
  wire [8:0] v65_at = v64 * 9'd16;
  wire [175:0] v65 = (past & ~({160'h0, {16{1'b1}}} << v65_at)) | ({160'h0, x} << v65_at);
  wire [175:0] v67 = we ? v65 : past;
  wire [3:0] v71 = 4'hb - b;
  wire [8:0] v72_at = v71 * 9'd16;
  wire [15:0] v72 = v72_at < 9'd176 ? past[v72_at[7:0] +: 16] : 16'bx;
  wire [6:0] v80_at = a[1:0] * 7'd16;
  wire [63:0] v80 = (reset & ~({48'h0, {16{1'b1}}} << v80_at)) | ({48'h0, x} << v80_at);
  wire [63:0] v82 = we ? v80 : reset;
  wire [6:0] v85_at = b[1:0] * 7'd16;
  wire [15:0] v85 = v85_at < 7'd64 ? reset[v85_at[5:0] +: 16] : 16'bx;
  wire [6:0] v91_at = a[1:0] * 7'd16 + 7'd8;
  wire [63:0] v91 = (lines & ~({56'h0, {8{1'b1}}} << v91_at)) | ({56'h0, x[7:0]} << v91_at);
  wire [63:0] v93 = we ? v91 : lines;
  wire [6:0] v97_at = b[1:0] * 7'd16;
  wire [63:0] v97 = (v93 & ~({56'h0, {8{1'b1}}} << v97_at)) | ({56'h0, y[7:0]} << v97_at);
  wire [63:0] v98 = other ? v97 : v93;
  wire [6:0] v101_at = b[3:2] * 7'd16;
  wire [15:0] v101 = v101_at < 7'd64 ? lines[v101_at[5:0] +: 16] : 16'bx;
  wire [7:0] v102 = v101[15:8];
  wire [6:0] v105_at = a[3:2] * 7'd16;
  wire [15:0] v105 = v105_at < 7'd64 ? lines[v105_at[5:0] +: 16] : 16'bx;
  wire [7:0] v106 = v105[7:0];
  wire [7:0] v107 = v102 ^ v106;
  reg [255:0] r0;
  always @(posedge clk)
    r0 <= v7;
  assign plain = r0;
  assign plain_o = v10;
  reg [255:0] r2;
  always @(posedge clk)
    r2 <= v38;
  assign twice = r2;
  assign twice_o = v41;
  reg [255:0] r4;
  always @(posedge clk)
    r4 <= v54;
  assign bytes = r4;
  assign bytes_o = v57;
  reg [15:0] r6;
  always @(posedge clk)
    r6 <= v72;
  assign past_o = r6;
  reg [175:0] r7;
  always @(posedge clk)
    r7 <= v67;
  assign past = r7;
  reg [63:0] r8;
  always @(posedge clk or negedge rst_n)
    if (!rst_n) r8 <= 64'h0;
    else r8 <= v82;
  assign reset = r8;
  assign reset_o = v85;
  reg [63:0] r10;
  always @(posedge clk)
    r10 <= v98;
  assign lines = r10;
  assign member_o = v107;
endmodule
