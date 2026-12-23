module top (
  input wire clk_i,
  input wire rst_ni,
  input wire rst_i,
  input wire clr_i,
  input wire en_i,
  input wire sel_i,
  input wire [7:0] a_i,
  input wire [7:0] b_i,
  output wire [7:0] plain_o,
  output wire [7:0] enabled_o,
  output wire [7:0] sync_o,
  output wire [7:0] async_o,
  output wire [7:0] high_o,
  output wire [7:0] cleared_o,
  output wire [7:0] unreset_o,
  output wire [7:0] split_o,
  output wire [7:0] blocked_o,
  output wire [7:0] held_o,
  output wire [7:0] swapped_o,
  output wire [7:0] last_o,
  output wire [7:0] delayed_o,
  output wire [7:0] only_reset_o,
  output wire falling_o,
  output wire seen_o
);
  wire [7:0] v9 = sel_i ? a_i : b_i;
  wire v12 = ~rst_ni;
  wire [7:0] v16 = v12 ? 8'h0 : a_i;
  wire v17 = v12 | en_i;
  wire v32 = clr_i | 1'h0;
  wire [7:0] v35 = v32 ? 8'h0 : a_i;
  wire v45 = rst_ni & en_i;
  wire [7:0] v51 = a_i ^ b_i;
  wire v52 = v51[0];
  wire v54 = v52 & en_i;
  wire [3:0] v61 = sel_i ? swapped_o[3:0] : a_i[3:0];
  wire [3:0] v68 = sel_i ? b_i[3:0] : a_i[5:2];
  wire [1:0] v71 = en_i ? 2'h0 : a_i[1:0];
  wire [3:0] v73 = en_i ? 4'h0 : v68;
  wire [1:0] v75 = en_i ? 2'h0 : a_i[7:6];
  wire [7:0] v76 = {v75, v73, v71};
  reg [7:0] r0;
  always @(posedge clk_i)
    r0 <= a_i;
  assign plain_o = r0;
  reg r1;
  always @(negedge clk_i)
    r1 <= a_i[0];
  assign falling_o = r1;
  reg [7:0] r2;
  always @(posedge clk_i)
    if (en_i) r2 <= v9;
  assign enabled_o = r2;
  reg [7:0] r3;
  always @(posedge clk_i)
    if (v17) r3 <= v16;
  assign sync_o = r3;
  reg [7:0] r4;
  always @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) r4 <= 8'h5a;
    else if (en_i) r4 <= a_i;
  assign async_o = r4;
  reg [7:0] r5;
  always @(posedge clk_i or posedge rst_i)
    if (rst_i) r5 <= 8'hff;
    else r5 <= a_i;
  assign high_o = r5;
  reg [7:0] r6;
  always @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) r6 <= 8'h0;
    else r6 <= v35;
  assign cleared_o = r6;
  reg [7:0] r7;
  always @(posedge clk_i)
    if (rst_ni) r7 <= a_i;
  assign unreset_o = r7;
  reg [3:0] r8;
  always @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) r8 <= 4'h3;
    else r8 <= b_i[3:0];
  assign split_o[3:0] = r8;
  reg [3:0] r9;
  always @(posedge clk_i)
    if (rst_ni) r9 <= b_i[7:4];
  assign split_o[7:4] = r9;
  reg [7:0] r10;
  always @(posedge clk_i)
    if (v45) r10 <= a_i;
  assign held_o = r10;
  reg [7:0] r11;
  always @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) r11 <= 8'h11;
    else if (1'h0) r11 <= 8'bx;
  assign only_reset_o = r11;
  reg [7:0] r12;
  always @(posedge clk_i)
    r12 <= v51;
  assign blocked_o = r12;
  reg [3:0] r13;
  always @(posedge clk_i)
    if (sel_i) r13 <= swapped_o[7:4];
  assign swapped_o[3:0] = r13;
  reg [3:0] r14;
  always @(posedge clk_i)
    if (en_i) r14 <= v61;
  assign swapped_o[7:4] = r14;
  reg r15;
  always @(posedge clk_i)
    r15 <= v54;
  assign seen_o = r15;
  reg [7:0] r16;
  always @(posedge clk_i)
    r16 <= v76;
  assign last_o = r16;
  reg [7:0] r17;
  always @(posedge clk_i)
    r17 <= a_i;
  assign delayed_o = r17;
endmodule
